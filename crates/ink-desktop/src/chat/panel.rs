use ink_provider::Driver;
use rune::{Drag, El, Key, Phase, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Select, SelectOption, TextArea};

use super::{
    Access, Delivery, Layer, Thread, Visibility, conversations, images, mentions, open, send,
    timeline,
};
use crate::{
    extensions, icons,
    settings::{self, Panel, t, tf},
    state::Ink,
    tabs,
    theme::{ink, kit, menu_kit},
    voice,
    widgets::{self, mini, surface},
};

pub const COMPOSER: &str = "chat/message";
/// The height of the row of controls under the message.
pub const CONTROLS: f32 = 32.;

fn manage(s: &mut Ink, tx: &mut Tx) {
    settings::open(s, Panel::Providers, tx);
}

const GAP: f32 = 10.;
const COLLAPSED: f32 = 40.;

fn width_limits(s: &Ink) -> (f32, f32) {
    let [min, max] = settings::CHAT_WIDTH;
    let left = if s.layers_open { s.layers_width() } else { 0. };
    // Leave space to work on the canvas even at the widest drag position.
    let room = s.view.size[0] - left - 4. * ink().gutter - 200.;
    (min, room.clamp(min, max))
}

pub fn reserved_width(s: &Ink) -> f32 {
    if !s.chat.is_open() {
        return 0.;
    }
    let (min, max) = width_limits(s);
    settings::prefs().chat_width.clamp(min, max)
}

fn height_limits(s: &Ink) -> (f32, f32) {
    let room = (s.panel_height() - GAP).max(0.);
    let above = if crate::requests::review_open(s) && !extensions::drawer_open(s) {
        // The default round has a heading, progress, handoff and two assignment rows.
        228.
    } else if s.inspector_open || extensions::drawer_open(s) {
        // The upper panel scrolls when only its footer and one property fit.
        48. + widgets::CONTROL
    } else {
        0.
    };
    let min = room.min(248.);
    (min, (room - above).max(min))
}

pub fn reserved_height(s: &Ink) -> f32 {
    if s.at_home || settings::is_open(s) {
        return 0.;
    }
    match s.chat.visibility {
        Visibility::Hidden => 0.,
        Visibility::Collapsed | Visibility::FoldedForReview => COLLAPSED + GAP,
        Visibility::Open => {
            let (min, max) = height_limits(s);
            // Moving the toolbar below the panels must not resize chat during a width drag.
            let bottom = ink().bar_height + 2. * ink().gutter;
            let default = (s.view.size[1] - crate::chrome::panel_top() - bottom) * 0.6;
            settings::prefs()
                .chat_height
                .unwrap_or(default)
                .clamp(min, max)
                + GAP
        }
    }
}

#[derive(Clone, Copy)]
enum Edge {
    Left,
    Top,
}

fn divider(s: &Ink, edge: Edge, size: f32) -> El {
    let k = &*kit();
    let grip = el().radius(1.5).fill(k.c.border_strong);
    let (handle, (min, max)) = match edge {
        Edge::Left => (
            row()
                .key("chat/resize-width")
                .pin(Some(0.), Some(GAP + 12.), None, Some(12.))
                .w(GAP)
                .cursor(rune::Cursor::ResizeEw)
                .label(t("Resize chat width"))
                .child(grip.w(3.).h(32.)),
            width_limits(s),
        ),
        Edge::Top => (
            row()
                .key("chat/resize")
                .pin(Some(GAP + 12.), Some(0.), Some(12.), None)
                .h(GAP)
                .cursor(rune::Cursor::ResizeNs)
                .label(t("Resize chat height"))
                .child(grip.w(32.).h(3.)),
            height_limits(s),
        ),
    };
    handle
        .center()
        .hover(k.c.hover)
        .radius(k.radius.sm)
        .role("separator")
        .help(t("Drag to resize · Double-click to reset"))
        .preserve_focus_on_press(true)
        .on_drag(move |_: &mut Ink, d: &mut Drag, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                let prefs = settings::prefs();
                let saved = match edge {
                    Edge::Left => prefs.chat_width,
                    Edge::Top => prefs.chat_height.unwrap_or_default(),
                };
                d.data_xy = [size, saved];
                return;
            }
            let [start, saved] = d.data_xy;
            let delta = match edge {
                Edge::Left => d.dx,
                Edge::Top => d.dy,
            };
            let next = if d.cancelled() {
                saved
            } else if d.clicks == 2 {
                match edge {
                    Edge::Left => settings::Prefs::default().chat_width,
                    Edge::Top => 0.,
                }
            } else if delta == 0. || min == max {
                saved
            } else {
                (start - delta).clamp(min, max)
            };
            let set = |p: &mut settings::Prefs| match edge {
                Edge::Left => p.chat_width = next,
                Edge::Top => p.chat_height = (next > 0.).then_some(next),
            };
            if d.phase == Phase::Up && !d.cancelled() {
                settings::change(set);
            } else {
                settings::preview(set);
            }
        })
}

pub(super) const HEADER_BUTTON: f32 = 26.;

pub(super) fn header_button(
    key: &str,
    glyph: &'static rune::Icon,
    label: &str,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    mini(key.into(), glyph, label, press)
        .size(HEADER_BUTTON, HEADER_BUTTON)
        .press_on_return()
}

fn header(s: &Ink, layer: &mut Vec<El>, width: f32) -> El {
    const INSET: f32 = 6.;
    const BUTTON_GAP: f32 = 2.;
    const PAIR: f32 = 2. * HEADER_BUTTON + BUTTON_GAP;
    const SEPARATOR: f32 = 17.;
    let k = &*kit();
    let chat = &s.chat;
    let thread = chat.threads.first();
    let new_chat = || {
        header_button(
            "chat/new",
            &icons::PLUS,
            "New chat",
            conversations::new_chat,
        )
    };
    let leading = match thread {
        Some(thread) if !chat.history => {
            let room = width - 3. * INSET - 2. * PAIR - SEPARATOR;
            conversations::strip(s, thread, room, new_chat())
        }
        _ => {
            let title = if chat.history {
                t("Chat history")
            } else {
                tabs::title(s, s.tab_id)
            };
            row()
                .key("chat/header-title")
                .grow(1.)
                .min_w(0.)
                .pl(INSET)
                .items_center()
                .child(
                    text(title)
                        .font(k.ty.ui_medium)
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .help_when_truncated(title),
                )
                .children(thread.map(|_| new_chat()))
        }
    };
    let history = thread.map(|_| {
        let (glyph, label) = if chat.history {
            (&icons::PAGE_BACK, "Back to chat")
        } else {
            (&icons::HISTORY, "History")
        };
        header_button("chat/history", glyph, label, toggle_history)
    });
    let collapse = header_button("chat/collapse", &icons::MINUS, "Collapse chat", |s, tx| {
        s.chat.dismiss_menus();
        s.chat.visibility = Visibility::Collapsed;
        tx.blur();
    });
    row()
        .key("chat/header")
        .h(42.)
        .px(INSET)
        .items_center()
        .shrink_by(0.)
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(leading)
        .child(
            row()
                .ml(INSET)
                .gap(BUTTON_GAP)
                .child(super::comments::button(s, layer))
                .children(history),
        )
        .child(
            row()
                .w(SEPARATOR)
                .center()
                .child(el().w(1.).h(16.).fill(k.c.border_base)),
        )
        .child(row().gap(BUTTON_GAP).child(collapse).child(header_button(
            "chat/close",
            &icons::CLOSE,
            "Close chat",
            super::toggle,
        )))
}

pub fn build(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    let reserved = reserved_height(s);
    if reserved == 0. {
        return None;
    }
    let k = &*kit();
    let chat = &s.chat;
    let height = reserved - GAP;
    let pin = |panel: El| panel.pin(None, None, Some(ink().gutter), Some(s.panel_bottom()));
    if chat.is_collapsed() {
        let label = if chat.threads.iter().any(Thread::sending) {
            "Replying…"
        } else if chat.threads.first().is_some_and(Thread::has_message) {
            "Resume draft"
        } else {
            "Chat"
        };
        let bar = row().key("chat-dock").h(height).px(4.).items_center();
        return Some(pin(surface(bar).child(
            Button::new(t(label))
                .variant(ButtonVariant::Ghost)
                .leading_with(|c| icon(&icons::MESSAGE, 16.).color(c))
                .on_press(open)
                .build(k)
                .key("chat/restore"),
        )));
    }

    let width = reserved_width(s);
    let header = header(s, layer, width);
    let body = if let Some(thread) = chat.threads.first() {
        if chat.history {
            history(s).key("chat/history-view")
        } else if let Some(review) = timeline::active_review(s, thread) {
            review
        } else {
            let setup = voice::card(s);
            let cramped =
                setup.is_some() && (height < 350. || (height < 520. && voice::is_offering(s)));
            let mut conversation = col().key("chat/conversation").w_full().grow(1.).min_h(0.);
            if cramped {
                conversation = conversation.child(
                    k.scroll_bar(
                        col()
                            .key("chat/setup")
                            .grow(1.)
                            .min_h(0.)
                            .scroll(ScrollSpec::default())
                            .children(setup),
                    ),
                );
            } else {
                conversation = conversation
                    .child(agent_tabs(s, thread, layer, width))
                    .child(timeline::messages(s, thread, height))
                    .children(setup);
            }
            if chat.show_agent_footer(thread) {
                conversation.child(agent_footer(s, thread, layer))
            } else {
                images::target(conversation.child(composer(s, thread, layer, width, height)))
            }
        }
    } else if s.ext.settings.t3.scanning {
        text(t("Looking for providers…")).font(k.ty.ui).px(16.)
    } else {
        col()
            .w_full()
            .grow(1.)
            .center()
            .gap(12.)
            .child(text(t("Add a provider to start a chat.")).font(k.ty.ui))
            .child(
                Button::new(t("Add provider"))
                    .on_press(manage)
                    .build(k)
                    .key("chat/add"),
            )
    };
    let panel = surface(col().key("chat").w(width).h(height))
        .preserve_focus_on_press(true)
        .on_key_preview(conversations::cycle)
        .clip_rounded(k.radius.xl)
        .child(header)
        .child(body);
    Some(pin(el()
        .key("chat-bounds")
        .w(width + GAP)
        .h(height + GAP)
        .child(
            el().key("chat-dock")
                .w(width)
                .h(height)
                .pin(None, None, Some(0.), Some(0.))
                .child(panel),
        )
        .child(divider(s, Edge::Top, height))
        .child(divider(s, Edge::Left, width))))
}

pub(super) fn short_label(value: &str, len: usize) -> String {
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
    let steering = matches!(item.delivery, Delivery::Steering(_));
    let (label, help) = match item.delivery {
        Delivery::Steering(_) => ("Steering…", "Waiting for the agent to accept this message"),
        Delivery::Paused => ("Draft", "Unsent draft"),
        Delivery::Queued => ("Queued", "Sends when this reply finishes"),
    };
    let can_steer = matches!(item.delivery, Delivery::Queued) && thread.can_steer(&item.mentions);
    let images = item.mentions.images.len();
    let message = match images {
        0 => item.draft.text.clone(),
        _ if images::named(&item.draft).next().is_some() => item.draft.text.clone(),
        _ if item.draft.text.trim().is_empty() => images::count(images),
        _ => format!("{} · {}", images::count(images), item.draft.text),
    };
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
                    .help(t(help)),
            )
            .child(
                text(&message)
                    .font(k.ty.small)
                    .min_w(0.)
                    .shrink()
                    .grow(1.)
                    .truncate()
                    .help_when_truncated(&message),
            )
            .children(can_steer.then(|| {
                Button::new(t("Steer"))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .disabled(thread.dictation.is_some())
                    .on_press(super::steer_queued)
                    .build(k)
                    .key("chat/queue-steer")
                    .help(t("Send this message to the agent now"))
            }))
            .child(
                Button::new(t(if thread.has_draft() { "Swap" } else { "Edit" }))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .disabled(steering || thread.dictation.is_some())
                    .on_press(|s: &mut Ink, tx: &mut Tx| {
                        s.chat.active().edit_queued();
                        tx.focus(COMPOSER, false);
                    })
                    .build(k)
                    .key("chat/queue-edit"),
            )
            .children((!steering).then(|| {
                mini(
                    "chat/queue-remove".into(),
                    &icons::CLOSE,
                    "Remove",
                    |s, tx| {
                        s.chat.active().queued = None;
                        tx.focus(COMPOSER, false);
                    },
                )
            })),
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

fn agent_footer(s: &Ink, thread: &Thread, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let parent = thread.lead();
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
            text(t(thread.scope(&s.access).label()))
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
    let short = height < 310.;
    let effective = thread.scope(&s.access);
    let limited = thread.limited(&s.access);
    let variation = thread.variation_request(effective);
    let lines = if thread.show_full_brief(effective) {
        if short { 4 } else { 5 }
    } else if short {
        1
    } else if height < 380. || thread.queued.is_some() {
        2
    } else {
        5
    };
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
        .auto_grow(1, lines)
        .scroll_bar_styled(
            rune_kit::ScrollBarStyle::from_kit(k)
                .thumb(k.c.icon_muted)
                .thumb_hover(k.c.icon_base)
                .min_thumb(8.)
                .always_visible(),
        )
        .on_edit(|s: &mut Ink| &mut s.chat.active().draft)
        .on_submit(send)
        .on_key_preview(|s: &mut Ink, e, tx| {
            if e.key != Key::Enter || !e.mods.cmd || e.mods.shift || e.mods.alt {
                return false;
            }
            let thread = s.chat.active();
            if !thread.sending() || thread.draft.is_composing() {
                return false;
            }
            let id = thread.id;
            super::submit(s, id, true);
            tx.focus(COMPOSER, false);
            true
        });
    let field = mentions::field(s, thread, field, layer, width)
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
                (thread.has_message() && s.chat.can_message(thread)).then(|| {
                    let steer = thread.can_steer(&thread.mentions);
                    Button::new(t(if steer { "Steer" } else { "Queue" }))
                        .variant(ButtonVariant::Neutral)
                        .on_press(send)
                        .build(k)
                        .key(if steer { "chat/steer" } else { "chat/queue" })
                        .help(t(if !steer {
                            "Send after this reply · Enter"
                        } else if cfg!(target_os = "macos") {
                            "Steer this reply · Enter. Queue for later · ⌘Enter"
                        } else {
                            "Steer this reply · Enter. Queue for later · Ctrl+Enter"
                        }))
                }),
            )
            .child(stop_button(thread, k))
    } else {
        let enabled = (thread.has_message() || voice::is_awaited(s))
            && s.chat.can_message(thread)
            && (!from_t3 || ink_provider::t3::connected());
        let (label, help) = variation.unwrap_or(("Send", "Send · Enter"));
        let button = row()
            .key("chat/send")
            .role("button")
            .label(t(label))
            .help(t(help))
            .h(30.)
            .min_w(30.)
            .px(if variation.is_some() { 10. } else { 0. })
            .gap(4.)
            .radius(15.)
            .center()
            .aria_disabled(!enabled);
        let (button, fg) = if enabled {
            (
                k.interactive(button.fill(k.c.bg_accent))
                    .keyboard_focus_only()
                    .on_press(send),
                rune_kit::legible_on_all(k.c.submit_fg, &[k.c.bg_accent], 4.5),
            )
        } else {
            (button.fill(k.c.surface_raised), k.c.icon_muted)
        };
        button
            .children(variation.map(|_| text(t(label)).font(k.ty.small_medium).color(fg)))
            .child(icon(&icons::UP, 17.).color(fg))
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
    if can_share && (thread.parent.is_none() || access != Access::Off) {
        controls = controls.child(mentions::button());
    }
    controls = controls.child(images::button());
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
            text(t(effective.label()))
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
    } else if can_share {
        let options = [
            (
                Access::Propose,
                if limited {
                    "Limited by Agents"
                } else {
                    "You approve each edit"
                },
            ),
            (Access::Review, "View the canvas"),
            (Access::Off, "Keep the canvas private"),
        ]
        .map(|(a, detail)| {
            SelectOption::new(a.label(), format!("{} · {}", t(a.label()), t(detail)))
                .disabled(limited && a == Access::Propose)
                .group(t("Changing access starts a new chat"))
        });
        let mut picker = Select::options("chat/access", options)
            .label(t("Canvas access"))
            .control_size(ControlSize::Small);
        if !narrow {
            picker = picker.icon(if effective == Access::Review {
                &icons::EYE
            } else {
                &icons::SHIELD
            });
        }
        Some(
            picker
                .menu_min_width(300.)
                .press_on_return(true)
                .current(Some(effective.label()))
                .current_label(Some(t(effective.label())))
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
    let limit_link = (limited && can_share && access != Access::Off).then(|| {
        let session = thread
            .grant
            .as_ref()
            .is_some_and(|g| s.access.level_override(g.session()).is_some());
        rune_kit::Link::new(t(if compact && follow.is_some() {
            "Agents"
        } else {
            "Limited by Agents"
        }))
        .font(k.ty.small_medium)
        .help(t(if session {
            "Manage this session in Agents"
        } else {
            "Manage default access for this window"
        }))
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            s.chat.dismiss_menus();
            if session {
                s.ext.settings.access_menu = None;
                s.open = Some(crate::state::Open::Activity);
            } else {
                extensions::open_extensions(s);
                // Leave room for the default role and its window-wide scope.
                if s.right_panel_room() < 154. {
                    s.chat.visibility = Visibility::Collapsed;
                }
                tx.focus_when_shown("permissions/access", tx.by_keys());
            }
        })
        .build(k)
        .key("chat/permissions")
    });

    let scope = if from_t3 {
        Some(
            text(t("T3 Code · Scratch"))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
    } else {
        None
    };
    let latest = timeline::latest(thread, narrow || from_t3 || follow.is_some() || limited);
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
                    .children(limit_link)
                    .children(access_button)
            },
        );
    let border = if s.chat.dropping {
        k.c.border_focus
    } else if thread.draft.focused {
        k.c.border_strong
    } else {
        k.c.border_base
    };
    let bottom = if short { 5. } else { 11. };
    col().w_full().px(11.).pb(bottom).pt(5.).child(
        col()
            .w_full()
            .key("chat/composer")
            .radius(13.)
            .border(1., border)
            .fill(k.c.layer_02)
            .px(8.)
            .py(if short { 4. } else { 8. })
            .gap(if short { 2. } else { 4. })
            .children(queued_message(thread))
            .children(scope)
            .children(images::strip(&thread.mentions.images, width - 40., short))
            .child(
                row()
                    .w_full()
                    .items_start()
                    .child(field.min_w(0.).shrink())
                    .children(timeline::usage(thread, layer)),
            )
            .children(
                (access == Access::Off && mentions::has_layer(&thread.draft)).then(|| {
                    text(t("Choose Review only to share tagged layers."))
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .wrap()
                }),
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
        .child(if let Some(img) = &layer.image {
            el().size(18., 18.)
                .radius(k.radius.sm)
                .pixels_fit(img.pixels(), rune::SurfaceFit::Fit)
        } else {
            icon(layer.glyph, 16.).color(k.c.icon_muted)
        })
        .child(
            text(&layer.name)
                .font(k.ty.small_medium)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .help(format!("{} · {}", layer.name, layer.id))
}

fn toggle_history(s: &mut Ink, tx: &mut Tx) {
    s.chat.dismiss_menus();
    s.chat.history = !s.chat.history;
    if s.chat.history {
        tx.focus("chat/threads", tx.by_keys());
    } else {
        conversations::focus_active(s, tx);
    }
}

fn history(s: &Ink) -> El {
    let k = &*kit();
    let mut list = col()
        .key("chat/threads")
        .focus_group()
        .on_key(|s: &mut Ink, e, tx| {
            match e.key {
                Key::Escape => toggle_history(s, tx),
                Key::Backspace | Key::Delete => {}
                _ => return false,
            }
            true
        })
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
            && !thread.has_draft()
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
        let title = thread.title();
        let open = s.chat.open_tabs.ids().contains(&thread.lead());
        let status = s.chat.tab_status(thread);
        let meta = if let Some(item) = &thread.queued {
            match item.delivery {
                Delivery::Steering(_) => "Steering…",
                Delivery::Queued => "Queued",
                Delivery::Paused => "Draft",
            }
        } else if status == Some(rune_kit::shell::TabItemStatus::Busy) {
            "Replying…"
        } else if status == Some(rune_kit::shell::TabItemStatus::Failed) {
            "Failed"
        } else if status == Some(rune_kit::shell::TabItemStatus::Unread) {
            "New reply"
        } else if thread.has_draft() {
            "Draft"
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
            .label(&title)
            .focusable(true)
            .press_on_return()
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                s.chat.switch(id);
                conversations::focus_active(s, tx);
            })
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.)
                    .child(
                        text(&title)
                            .font(k.ty.ui_medium)
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                            .help_when_truncated(&title),
                    )
                    .child(
                        text(t(if open { "Open" } else { "Reopen" }))
                            .font(k.ty.small_medium)
                            .color(if open {
                                k.c.text_muted
                            } else {
                                k.c.text_accent
                            }),
                    ),
            )
            .child(
                text(format!(
                    "{} · {} · {}",
                    super::picker::label(&s.ext.settings.t3, &thread.provider),
                    t(meta),
                    t(thread.scope(&s.access).label())
                ))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
            ),
        )
    }
    col().w_full().grow(1.).min_h(0.).child(k.scroll_bar(list))
}
