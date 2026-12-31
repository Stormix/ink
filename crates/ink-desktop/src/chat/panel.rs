use crate::wet::Pours;
mod add;
use crate::widgets::Button;
use ink_provider::Driver;
use rune::{Drag, El, Key, Phase, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{
    ButtonVariant, ControlSize, Menu, MenuItem, Placement, Select, SelectOption, TextArea,
};

use super::{
    Access, Delivery, Layer, Thread, agent_menu,
    ask::{self, FollowUp},
    compose, conversation_shown, conversations, images, light, mentions,
    place::{self, LINE},
    previews, selection, send, timeline,
};
use crate::{
    icons,
    icons::icon,
    settings::{self, Panel, Section, t, tf},
    state::Ink,
    theme::{ink, kit, menu_kit},
    voice,
    widgets::{accent_button, dot, keyboard_button, mini, surface},
};

pub const COMPOSER: &str = "chat/message";
/// The height of the row of controls under the message.
const CONTROLS: f32 = 28.;

fn manage(s: &mut Ink, tx: &mut Tx) {
    settings::open(s, Panel::Settings(Section::Agents), tx);
}

/// How wide a menu of the chat can be without covering what is on the right.
pub(super) fn menu_width(s: &Ink, most: f32) -> f32 {
    let room = s.place().right - ink().gutter;
    room.clamp(280., most)
}

/// How high a menu above the message box can be.
pub(super) fn menu_height(s: &Ink, most: f32) -> f32 {
    const MARGIN: f32 = 8.;
    let place = s.place();
    let (top, lines) = match place.ask {
        Some(ask) if place.left_width == 0. && conversation_shown(s) => {
            (ask.y + ask.h - INNER - message_box_height(s), CARD_LINES)
        }
        Some(ask) if place.left_width == 0. => (ask.y, 1),
        Some(ask) => (ask.y, place::lines(place.column())),
        None => (place.column(), CARD_LINES),
    };
    // About how many lines the message has, because it grows into the menu's room.
    let text = s.chat.threads.first().map_or(0, |t| t.draft.text.len());
    let grown = (text / 32).min(lines - 1) as f32 * 17.;
    let room = top - grown - 2. * MARGIN;
    room.min(most).max(180.)
}

/// Placement decides whether the left panel fits and clamps this preference to the available space.
pub fn card_request(s: &Ink) -> Option<f32> {
    super::card_open(s).then(|| settings::prefs().chat_height.unwrap_or_default())
}

fn divider(s: &Ink, width: f32, height: f32) -> El {
    let k = &*kit();
    let [least, most] = s.place().card_heights(width);
    row()
        .key("chat/resize")
        .pin(Some(12.), Some(0.), Some(12.), None)
        .h(9.)
        .cursor(rune::Cursor::ResizeNs)
        .label(t("Resize chat height"))
        .child(el().fill(k.c.border_strong).w(28.).h(3.))
        .center()
        .hover(k.c.hover)
        .radius(k.radius.sm)
        .role("separator")
        .help(t("Drag to resize. Double-click to reset."))
        .preserve_focus_on_press(true)
        .on_drag(move |_: &mut Ink, d: &mut Drag, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data_xy = [height, settings::prefs().chat_height.unwrap_or_default()];
                return;
            }
            let [start, saved] = d.data_xy;
            let next = if d.cancelled() {
                saved
            } else if d.clicks == 2 {
                0.
            } else if d.dy == 0. || least == most {
                saved
            } else {
                (start - d.dy).clamp(least, most)
            };
            let set = |p: &mut settings::Prefs| p.chat_height = (next > 0.).then_some(next);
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

/// The conversations and what can be done with them. The chat card also folds from here.
fn header(s: &Ink, width: f32, card: bool) -> El {
    if !card {
        return conversations::header(s);
    }
    const INSET: f32 = 8.;
    const BUTTON_GAP: f32 = 2.;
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
            let room = width - 4. * INSET - 3. * HEADER_BUTTON - SEPARATOR;
            conversations::strip(s, thread, room, new_chat())
        }
        _ => {
            let title = t(if chat.history {
                "Chat history"
            } else {
                "New chat"
            });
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
    let mut header = row()
        .key("chat/header")
        .h(42.)
        .px(INSET)
        .items_center()
        .shrink_by(0.)
        .border_sides([0., 0., 1., 0.], k.c.border_base);
    {
        let fold = header_button(
            "chat/fold",
            &icons::CHEVRON_DOWN,
            "Fold chat",
            super::toggle,
        );
        header = header.child(fold.mr(INSET));
    }
    header = header
        .child(leading)
        .child(row().ml(INSET).gap(BUTTON_GAP).children(history));
    {
        header = header
            .child(
                row()
                    .w(SEPARATOR)
                    .center()
                    .child(el().w(1.).h(16.).fill(k.c.border_base)),
            )
            .child(header_button(
                "chat/dock",
                &icons::PANEL_LEFT,
                "Open in the left panel",
                |s, tx| {
                    settings::show_tab(s, crate::state::LeftTab::Chat);
                    compose(s, tx);
                },
            ));
    }
    header
}

/// The conversation without its message box. `height` is what it gets with its header.
pub fn conversation(s: &Ink, layer: &mut Vec<El>, width: f32, height: f32) -> El {
    main(s, layer, width, height, false)
}

fn main(s: &Ink, layer: &mut Vec<El>, width: f32, height: f32, card: bool) -> El {
    let k = &*kit();
    let chat = &s.chat;
    let header = header(s, width, card);
    let height = height - 42.;
    let body = if let Some(thread) = chat.threads.first() {
        if chat.history {
            conversations::list(s).key("chat/history-view")
        } else {
            let conversation = col()
                .key("chat/conversation")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .child(agent_tabs(s, thread, layer, width))
                .child(timeline::messages(s, thread, width, height));
            images::target(conversation)
        }
    } else {
        let words = |words: &'static str| text(t(words)).wrap().align(rune::Align::Center);
        col()
            .key("chat/start")
            .w_full()
            .grow(1.)
            .min_h(0.)
            .center()
            .px(24.)
            .gap(8.)
            .child(words("Chat with an agent about this design").font(k.ty.ui_medium))
            .child(
                words("Add a provider, such as Claude Code or Codex, to start.")
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .max_w(232.),
            )
    };
    col()
        .key("chat")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .preserve_focus_on_press(true)
        .on_key_preview(conversations::cycle)
        .child(header)
        .child(body)
}

/// How a message box fits where it is.
#[derive(Clone, Copy)]
struct Fit {
    width: f32,
    lines: usize,
    /// Only the draft and controls show while the conversation is folded.
    folded: bool,
    /// Says which conversation gets the message, because it isn't on screen.
    named: bool,
}

fn has_scope(s: &Ink, thread: &Thread) -> bool {
    thread.planning
        || thread.sending()
        || thread.queued.is_some()
        || thread.dictation.is_some()
        || !thread.mentions.images.is_empty()
        || selection::visible(s, thread)
        || ((!thread.turns.is_empty() || thread.context.is_some())
            && (!conversation_shown(s) || s.chat.history))
}

/// How high the message box under the left panel is, while its message has one line.
pub fn message_box_height(s: &Ink) -> f32 {
    let Some(thread) = s.chat.threads.first() else {
        return 88.;
    };
    if s.chat.show_agent_footer(thread) {
        return 92.;
    }
    let base = place::full_height(!thread.mentions.images.is_empty(), thread.queued.is_some());
    let scope = has_scope(s, thread);
    let wet = ink().wet.is_some();
    let warning = thread.access == Access::Off && mentions::has_layer(&thread.draft);
    let voice_draft = thread.dictation.is_some() && thread.has_draft();
    base + if wet {
        44.
    } else if scope {
        0.
    } else {
        -24.
    } + if warning { 32. } else { 0. }
        + if voice_draft { 30. } else { 0. }
        + if thread.context.is_some() { 36. } else { 0. }
}

/// Keep the sent message in sight without switching away from the design tab.
pub fn working(s: &Ink) -> Option<El> {
    let thread = s.chat.threads.first()?;
    if conversation_shown(s) || thread.parent.is_some() || s.left_body() < 180. {
        return None;
    }
    if ink().wet.is_some() {
        return super::signal::view(s, thread);
    }
    if !thread.sending() {
        return None;
    }
    let turn = thread.turns.last()?;
    let prompt = turn
        .follow_ups
        .last()
        .map_or(&turn.prompt, |message| &message.prompt);
    let k = &*kit();
    let summary = prompt
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_else(|| t("Attached files"));
    let status = tf("{0} is working", &[agent_menu::name(s, thread)]);
    Some(
        col()
            .key("chat/working")
            .w_full()
            .h(76.)
            .shrink_by(0.)
            .px(12.)
            .child(
                row()
                    .w_full()
                    .h(34.)
                    .items_center()
                    .px(12.)
                    .fill(k.c.layer_02)
                    .child(
                        text(summary)
                            .font(k.ty.ui)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                            .help_when_truncated(summary),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .h(42.)
                    .items_center()
                    .gap(8.)
                    .child(thread.actor(s).working())
                    .child(
                        text(status)
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ),
            ),
    )
}

/// The message box under the left panel, where `column` is the height of both.
pub fn message_box(s: &Ink, layer: &mut Vec<El>, width: f32, column: f32) -> El {
    let Some(thread) = s.chat.threads.first() else {
        return nobody(s).h(message_box_height(s));
    };
    if s.chat.show_agent_footer(thread) {
        return calm("chat/composer")
            .h(message_box_height(s))
            .child(agent_footer(s, thread, layer));
    }
    let fit = Fit {
        width,
        lines: if ink().wet.is_some() && column >= 600. {
            6
        } else {
            place::lines(column)
        },
        folded: false,
        named: !conversation_shown(s) || s.chat.history,
    };
    images::target(composer(s, thread, layer, fit)).on_key_preview(conversations::cycle)
}

/// One row in place of a message box.
fn calm(key: &'static str) -> El {
    row()
        .key(key)
        .w_full()
        .h(LINE)
        .shrink_by(0.)
        .pl(16.)
        .pr(8.)
        .gap(8.)
        .items_center()
        .fill(ink().context.ask)
        .border_sides([1., 0., 0., 0.], kit().c.border_base)
        .hit()
        .on_background_press(|_: &mut Ink| {})
}

fn nobody(s: &Ink) -> El {
    let k = &*kit();
    let base = col()
        .key("chat/composer")
        .w_full()
        .h(88.)
        .px(12.)
        .py(14.)
        .gap(14.)
        .fill(ink().context.ask)
        .shrink_by(0.)
        .hit()
        .on_background_press(|_: &mut Ink| {});
    let base = if ink().wet.is_some() {
        base.on_hover_change_any(crate::wet::near)
            .children(crate::wet::sea("", false, false, 0))
    } else {
        base
    };
    if s.ext.settings.t3.scanning {
        return base.child(
            row()
                .key("chat/scanning")
                .grow(1.)
                .items_center()
                .gap(8.)
                .child(icon(&icons::REFRESH_PAGE, 16.).color(k.c.icon_muted))
                .child(
                    text(t("Looking for providers…"))
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        );
    }
    base.child(
        row()
            .key("chat/no-provider")
            .h(18.)
            .items_center()
            .gap(8.)
            .child(icon(&icons::MESSAGE, 16.).color(k.c.icon_muted))
            .child(text(t("No provider yet")).font(k.ty.ui_medium)),
    )
    .child(
        timeline::primary(t("Add provider"))
            .on_press(manage)
            .build(k)
            .key("chat/add")
            .h(BUTTON),
    )
}

/// Floating Ask box, with the conversation above it when open.
pub fn card(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    let at = s.place();
    if at.left_width > 0. || s.at_home {
        return None;
    }
    let ask = at.ask?;
    let (width, height) = (ask.w, ask.h);
    let pin = |card: El| {
        card.size(width, height)
            .pin(Some(ask.x), Some(ask.y), None, None)
    };
    let thread = s.chat.threads.first();
    let footer = thread.filter(|thread| s.chat.show_agent_footer(thread));
    if !conversation_shown(s) {
        let Some(thread) = thread.filter(|_| footer.is_none()) else {
            let row = match footer {
                Some(thread) => calm("chat/composer")
                    .pl(8.)
                    .child(unfold(s, width))
                    .child(agent_footer(s, thread, layer)),
                None => nobody(s),
            };
            return Some(pin(row));
        };
        let fit = Fit {
            width,
            lines: 1,
            folded: true,
            named: false,
        };
        let draft = images::target(composer(s, thread, layer, fit));
        return Some(pin(draft.on_key_preview(conversations::cycle)));
    }
    const MIN_CONVERSATION: f32 = 42. + 64.;
    let k = &*kit();

    let below = match (thread, footer) {
        (_, Some(thread)) => row()
            .key("chat/composer")
            .w_full()
            .h(92.)
            .px(12.)
            .gap(8.)
            .items_center()
            .border_sides([1., 0., 0., 0.], k.c.border_base)
            .child(agent_footer(s, thread, layer)),
        (Some(thread), None) => {
            let fit = Fit {
                width: width - 2. * INNER,
                lines: CARD_LINES,
                folded: false,
                named: s.chat.history,
            };
            col()
                .w_full()
                .px(INNER)
                .pb(INNER)
                .max_h((height - MIN_CONVERSATION - 2.).max(0.))
                .scroll(ScrollSpec::default())
                .shrink_by(0.)
                .on_key_preview(conversations::cycle)
                .child(images::target(composer(s, thread, layer, fit)))
        }
        (None, None) => nobody(s),
    };
    let rest = height - INNER - message_box_height(s);
    let main = main(s, layer, width, rest, true).min_h(MIN_CONVERSATION);
    Some(pin(surface(col().key("chat-card"))
        .clip_rounded(k.radius.xl)
        .child(main)
        .child(below)
        .child(divider(s, width, height))))
}

/// Buttons in a message box, as high as Send.
const BUTTON: f32 = 28.;
/// The field while its message has one line.
const FIELD: f32 = 26.;
/// Around the message box in the chat card.
const INNER: f32 = 8.;
/// How many lines a message shows in the open chat card before it scrolls.
const CARD_LINES: usize = 5;

/// Opens the folded chat card. In a narrow one a dot says that an edit waits.
fn unfold(s: &Ink, width: f32) -> El {
    let k = &*kit();
    let count = previews::count(s);
    let button = header_button(
        "chat/unfold",
        &icons::CHEVRON_UP,
        "Show the conversation",
        super::toggle,
    )
    .size(28., 28.)
    .shrink_by(0.);
    if count == 0 || is_wide_line(width) {
        return button;
    }
    button
        .label(waiting_edits(count))
        .child(dot(k.c.bg_accent, 7.).pin(None, Some(2.), Some(2.), None))
}

/// Whether the folded card has room to say what the conversation is doing.
fn is_wide_line(width: f32) -> bool {
    width >= 420.
}

fn waiting_edits(count: usize) -> String {
    settings::tn(count, "Review {0} edit", "Review {0} edits")
}

/// What the folded card says beside the field: the selection or the conversation, its reply or an
/// edit to review.
fn line_status(s: &Ink, thread: &Thread, width: f32) -> Option<El> {
    let k = &*kit();
    let wide = is_wide_line(width);
    let chip = selection::chip(s, thread, wide).map(|chip| chip.mr(6.));
    if !wide || thread.has_draft() {
        return chip;
    }
    let small = |words: String| text(words).font(k.ty.small).color(k.c.text_muted);
    if thread.sending() {
        return Some(
            row()
                .items_center()
                .gap(6.)
                .mr(8.)
                .child(thread.actor(s).mark())
                .child(small(t("Replying").to_owned())),
        );
    }
    let count = previews::count(s);
    if count > 0 {
        return Some(
            Button::new(waiting_edits(count))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .leading_with(|_| dot(kit().c.bg_accent, 6.))
                .on_press(|s: &mut Ink, tx: &mut rune::Tx| previews::review_next(s, tx))
                .build(k)
                .key("chat/review-waiting"),
        );
    }
    if chip.is_some() {
        return chip;
    }
    let title = thread.title_beside_draft();
    Some(
        small(title.clone())
            .max_w(120.)
            .truncate()
            .help_when_truncated(title)
            .mr(6.),
    )
}

pub(super) fn short_label(value: &str, len: usize) -> String {
    let mut chars = value.chars();
    let mut label: String = chars.by_ref().take(len).collect();
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

pub(super) fn follow_button(s: &Ink, thread: &Thread) -> Option<El> {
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
    let images = &item.mentions.images;
    let message = match images.len() {
        0 => item.draft.text.clone(),
        _ if images::named(&item.draft).next().is_some() => item.draft.text.clone(),
        _ if item.draft.text.trim().is_empty() => images::count(images),
        _ => format!("{}: {}", images::count(images), item.draft.text),
    };
    Some(
        row()
            .key("chat/queued")
            .w_full()
            .h(28.)
            .fill(ink().context.cell)
            .pl(6.)
            .items_center()
            .gap(6.)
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
                    .size(44., 28.)
                    .help(t("Send this message to the agent now"))
            }))
            .children((!steering).then(|| {
                Button::new(t(if thread.has_draft() { "Swap" } else { "Edit" }))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .disabled(steering || thread.dictation.is_some())
                    .on_press(|s: &mut Ink, tx: &mut Tx| {
                        s.chat.active().edit_queued();
                        tx.focus(COMPOSER, false);
                    })
                    .build(k)
                    .key("chat/queue-edit")
                    .size(44., 28.)
            }))
            .children((!steering).then(|| {
                mini(
                    "chat/queue-remove".into(),
                    &icons::CLOSE,
                    "Remove queued message",
                    |s, tx| {
                        s.chat.active().queued = None;
                        tx.focus(COMPOSER, false);
                    },
                )
                .size(26., 28.)
                .help_anchor("chat/composer")
                .help_above()
            })),
    )
}

pub(super) fn stop_button(thread: &Thread, compact: bool) -> El {
    let k = &*kit();
    let id = thread.id;
    let label = t(if thread.stopping() {
        "Stopping…"
    } else {
        "Stop"
    });
    let base = row()
        .key("chat/stop")
        .role("button")
        .label(label)
        .help(label)
        .help_anchor("chat/composer")
        .help_above()
        .h(BUTTON)
        .center();
    let base = if compact {
        base.w(BUTTON)
            .child(icon(&icons::STOP, 16.).color(if thread.has_draft() {
                k.c.text_base
            } else {
                k.c.submit_fg
            }))
    } else {
        base.px(12.).child(text(label).font(k.ty.ui_medium))
    };
    let base = if compact && !thread.has_draft() {
        accent_button(base)
    } else {
        k.interactive(base.fill(k.c.layer_03))
    };
    let base = if compact && ink().wet.is_some() {
        base.size(32., 32.)
    } else {
        base
    };
    if thread.stopping() {
        return base.aria_disabled(true);
    }
    keyboard_button(base).on_press(move |s: &mut Ink, tx: &mut Tx| {
        s.chat.stop_child(id);
        if s.chat.active().parent.is_none() {
            tx.focus(COMPOSER, false);
        }
    })
}

fn identity(s: &Ink, thread: &Thread) -> El {
    let name = agent_menu::name(s, thread);
    row()
        .items_center()
        .gap(6.)
        .min_w(0.)
        .shrink()
        .child(agent_menu::mark(s, thread))
        .child(
            text(name)
                .font(kit().ty.ui_medium)
                .min_w(0.)
                .shrink()
                .truncate()
                .help_when_truncated(name),
        )
}

fn agent_footer(s: &Ink, thread: &Thread, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let parent = thread.lead();
    let action = if thread.sending() {
        stop_button(thread, false)
    } else {
        Button::new(t("Back to lead"))
            .variant(ButtonVariant::Neutral)
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                s.chat.switch(parent);
                tx.focus(COMPOSER, false)
            })
            .build(k)
            .key("chat/back-to-lead")
            .h(BUTTON)
    };
    let model = super::picker::label(&s.ext.settings.t3, &thread.provider);
    col()
        .grow(1.)
        .min_w(0.)
        .gap(4.)
        .child(
            row()
                .items_center()
                .gap(8.)
                .child(agent_menu::button(s, thread, layer, 110.))
                .child(el().grow(1.))
                .child(
                    text(t(thread.scope(&s.access).label()))
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                ),
        )
        .child(
            row()
                .items_center()
                .gap(8.)
                .child(
                    text(&model)
                        .font(k.ty.small)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .color(k.c.text_muted)
                        .help_when_truncated(model),
                )
                .children(
                    timeline::usage_percent(thread).map(|p| text(format!("{p}%")).font(k.ty.mono)),
                ),
        )
        .child(
            row()
                .items_center()
                .h(BUTTON)
                .children(follow_button(s, thread))
                .child(el().grow(1.))
                .child(action),
        )
}

pub(super) fn agent_status(thread: &Thread) -> &'static str {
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
        .flat_map(|plan| &plan.tasks)
        .filter_map(|task| s.chat.find(task.child?))
        .collect();
    if thread.parent.is_some() && !children.iter().any(|c| c.id == thread.id) {
        children.push(thread);
    }
    let limit = if width < 360. && children.len() > 2 {
        1
    } else {
        2
    };
    let overflow = children.len() > limit;
    if overflow
        && let Some(i) = children.iter().position(|child| child.id == thread.id)
        && i >= limit
    {
        children.swap(limit - 1, i);
    }
    if children.is_empty() {
        return el().key("chat/agents").h(0.);
    }
    let mut tabs = row()
        .key("chat/agents")
        .w_full()
        .h(42.)
        .pb(14.)
        .items_center()
        .px(10.)
        .gap(2.);
    let active = thread.id == lead.id;
    let leader = lead.actor(s);
    let mut lead_tab = row().key("chat/lead-tab").h(28.).items_center();
    if active {
        lead_tab = lead_tab
            .fill(ink().row)
            .gap(8.)
            .px(6.)
            .child(text(t("Lead")).font(k.ty.ui_medium))
            .help(leader.name);
    } else {
        let id = lead.id;
        lead_tab = lead_tab.child(
            k.interactive(
                row()
                    .key("chat/lead")
                    .h(28.)
                    .items_center()
                    .gap(8.)
                    .px(6.)
                    .radius(k.radius.sm),
            )
            .role("button")
            .keyboard_focus_only()
            .label(t("Back to lead"))
            .help(leader.name)
            .on_press(move |s: &mut Ink| s.chat.switch(id))
            .child(text(t("Lead")).font(k.ty.ui_medium).color(k.c.text_muted)),
        );
    }
    tabs = tabs.child(lead_tab);
    for &child in children.iter().take(limit) {
        let id = child.id;
        let actor = child.actor(s);
        let current = thread.id == id;
        let mut tab = row()
            .key(format!("chat/agent/{id}"))
            .w(0.)
            .grow(1.)
            .shrink()
            .h(28.)
            .items_center()
            .gap(6.)
            .px(6.);
        if current {
            tab = tab.fill(ink().row);
        }
        tabs = tabs.child(
            k.interactive(tab)
                .role("button")
                .label(format!("{}, {}", actor.name, agent_status(child)))
                .a11y_selected(current)
                .keyboard_focus_only()
                .help(format!(
                    "{}, {}, {}",
                    actor.name,
                    agent_status(child),
                    child.provider.name
                ))
                .on_press(move |s: &mut Ink| s.chat.switch(id))
                .child(
                    text(actor.name)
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
                    super::Run::Failed => Some(icon(k.glyph.circle_x, 16.).color(k.c.icon_base)),
                    super::Run::Sending(_) => {
                        Some(icon(&icons::OPEN_PATH, 16.).color(k.c.icon_base))
                    }
                    super::Run::Stopped => Some(icon(&icons::MINUS, 16.).color(k.c.icon_muted)),
                    _ => None,
                }),
        );
    }
    if overflow {
        tabs = tabs.child(
            Select::options(
                "chat/more-agents",
                children.iter().skip(limit).map(|c| {
                    SelectOption::new(
                        c.id.to_string(),
                        format!("{}, {}", c.actor(s).name, agent_status(c)),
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
            .pour_up(&menu_kit(), layer),
        );
    }
    tabs
}

pub(super) fn plan(s: &mut Ink, tx: &mut Tx) {
    let thread = s.chat.active();
    if thread.sending() || thread.parent.is_some() {
        return;
    }
    let (access, planning) = (thread.access, thread.planning);
    s.chat.fresh(access, !planning, true);
    tx.focus(COMPOSER, false);
}

fn plus(s: &Ink, thread: &Thread, layer: &mut Vec<El>, height: f32) -> El {
    let k = &*kit();
    let trigger = keyboard_button(k.interactive(row().size(26., 28.).center()))
        .label(t("Add to the draft"))
        .help(t("Add to the draft"))
        .help_anchor("chat/composer")
        .help_above()
        .child(icon(&icons::PLUS, 16.).color(k.c.icon_muted));
    if ink().wet.is_some() {
        super::comments::menu(s, layer);
        return add::tiles(s, thread, trigger.size(30., 32.), layer);
    }
    let menu = Menu::new("chat/plus")
        .label(t("Add to the draft"))
        .trigger(trigger)
        .placement(Placement::TopStart)
        .min_width(228.)
        .gutter(height - 29.)
        .focus_return(COMPOSER)
        .open(s.chat.plus)
        .on_toggle(|s: &mut Ink| {
            let open = !s.chat.plus;
            s.chat.dismiss_menus();
            s.chat.plus = open;
        })
        .on_close(|s: &mut Ink| s.chat.plus = false)
        .item(
            MenuItem::new(t("Add files…"))
                .key("chat/files")
                .on_select_tx(images::choose),
        )
        .item(
            MenuItem::new(t("Mention a layer"))
                .key("chat/mention")
                .shortcut("@")
                .disabled(
                    s.server.is_none() || (thread.parent.is_some() && thread.access == Access::Off),
                )
                .on_select_tx(|s: &mut Ink, tx| mentions::begin(s, tx, false)),
        )
        .item(
            MenuItem::new(t("Use a skill"))
                .key("chat/skill")
                .shortcut("/")
                .on_select_tx(|s: &mut Ink, tx| mentions::begin(s, tx, true)),
        )
        .item(
            MenuItem::new(t("Canvas comments…"))
                .key("chat/comments")
                .on_select_tx(super::comments::open),
        )
        .separator()
        .item(
            MenuItem::new(t(if thread.planning {
                "Exit plan"
            } else {
                "Plan with a team"
            }))
            .key("chat/plan")
            .disabled(thread.parent.is_some() || thread.sending())
            .on_select_tx(plan),
        )
        .pour_up(&menu_kit(), layer);
    super::comments::menu(s, layer);
    menu
}

fn queue(s: &mut Ink, tx: &mut Tx) {
    let thread = s.chat.active();
    if thread.sending() && !thread.draft.is_composing() {
        let id = thread.id;
        super::submit(s, id, true);
    }
    tx.focus(COMPOSER, false);
}

fn actions(s: &Ink, thread: &Thread, follow_up: Option<FollowUp>) -> El {
    let k = &*kit();
    if thread.sending() {
        return row()
            .items_center()
            .gap(12.)
            .children(follow_up.map(|choice| {
                let (key, label, help) = match choice {
                    FollowUp::SteerOrQueue => ("chat/steer", "Steer", "Steer this reply (Enter)"),
                    FollowUp::Queue => ("chat/queue", "Queue", "Send after this reply (Enter)"),
                };
                timeline::primary(t(label))
                    .on_press(send)
                    .build(k)
                    .key(key)
                    .size(58., BUTTON)
                    .help(t(help))
                    .help_anchor("chat/composer")
                    .help_above()
            }))
            .child(stop_button(thread, true));
    }
    let enabled = (thread.has_message() || voice::is_awaited(s))
        && s.chat.can_message(thread)
        && (thread.restored
            || thread.provider.driver != Driver::T3
            || ink_provider::t3::connected());
    let variation = thread.variation_request(thread.scope(&s.access));
    let (label, help) = variation.unwrap_or(("Send", "Send (Enter)"));
    let button = row()
        .key("chat/send")
        .role("button")
        .label(t(label))
        .help(t(help))
        .help_anchor("chat/composer")
        .help_above()
        .h(BUTTON)
        .min_w(BUTTON)
        .center()
        .aria_disabled(!enabled);
    let button = if ink().wet.is_some() && variation.is_none() {
        button.size(34., 34.)
    } else {
        button
    };
    let (button, fg) = if enabled {
        (
            keyboard_button(accent_button(button)).on_press(send),
            k.c.submit_fg,
        )
    } else {
        (button.fill(k.c.surface_disabled), ink().context.text_off)
    };
    if variation.is_some() {
        button
            .px(12.)
            .child(text(t(label)).font(k.ty.ui_medium).color(fg))
    } else {
        button.child(icon(&icons::UP, 16.).color(fg))
    }
}

fn scope(s: &Ink, thread: &Thread, named: bool, queue_later: bool) -> El {
    let k = &*kit();
    let plan_chip = thread.planning.then(|| {
        row()
            .key("chat/plan-chip")
            .h(22.)
            .items_center()
            .pl(6.)
            .gap(4.)
            .fill(k.c.layer_03)
            .child(icon(&icons::PLAN, 12.))
            .child(text(t("Plan")).font(k.ty.small_medium))
            .children((!thread.sending()).then(|| {
                header_button("chat/exit-plan", &icons::CLOSE, "Exit plan", plan)
                    .size(22., 22.)
                    .help_anchor("chat/composer")
                    .help_above()
            }))
    });
    let title = named.then(|| {
        let title = thread.title_beside_draft();
        text(&title)
            .min_w(0.)
            .shrink()
            .truncate()
            .font(k.ty.small)
            .color(k.c.text_muted)
            .help(tf("Goes to {0}", &[&title]))
            .help_anchor("chat/composer")
            .help_above()
    });
    let queue_button = queue_later.then(queue_button);
    row()
        .key("chat/scope")
        .w_full()
        .h(24.)
        .items_center()
        .gap(6.)
        .children(plan_chip)
        .children(selection::chip(s, thread, !thread.planning || !queue_later))
        .child(el().grow(1.))
        .children(title)
        .children(queue_button)
}

fn controls(
    s: &Ink,
    thread: &Thread,
    fit: Fit,
    layer: &mut Vec<El>,
    height: f32,
    follow_up: Option<FollowUp>,
    action: El,
) -> El {
    let wet = ink().wet.is_some();
    let mic = voice::button(s).map(|el| {
        let el = el.help_anchor("chat/composer");
        if wet { el.size(30., 32.).ml(2.) } else { el }
    });
    let variation = thread.variation_target().is_some();
    let action_width = if follow_up.is_some() {
        98.
    } else if variation {
        84.
    } else {
        28.
    };
    let room = fit.width - action_width - if wet { 100. } else { 74. };
    let usage = if room >= 135. {
        agent_menu::near_limit(thread)
    } else {
        None
    };
    let max_agent = room - if usage.is_some() { 42. } else { 0. };
    let status = fit
        .folded
        .then(|| line_status(s, thread, fit.width))
        .flatten();
    let menu = agent_menu::button(s, thread, layer, max_agent);
    row()
        .key("chat/controls")
        .w_full()
        .h(if wet { 34. } else { CONTROLS })
        .items_center()
        .pl(if wet { 16. } else { 8. })
        .pr(if wet { 12. } else { 10. })
        .child(plus(s, thread, layer, height))
        .children(mic)
        .children(status.map(|el| el.ml(8.).min_w(0.).shrink()))
        .children(usage)
        .child(el().grow(1.))
        .child(menu)
        .child(action.ml(4.))
}

fn queue_button() -> El {
    let k = &*kit();

    let help = if cfg!(target_os = "macos") {
        "Queue for later (⌘Enter)"
    } else {
        "Queue for later (Ctrl+Enter)"
    };
    Button::new(t("Queue"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Small)
        .on_press(queue)
        .build(k)
        .key("chat/queue")
        .size(76., 24.)
        .help(t(help))
        .help_anchor("chat/composer")
        .help_above()
}

fn composer(s: &Ink, thread: &Thread, layer: &mut Vec<El>, fit: Fit) -> El {
    let k = &*kit();
    let Fit { width, folded, .. } = fit;
    let wet = !folded && ink().wet.is_some();
    let effective = thread.scope(&s.access);
    let height = message_box_height(s);
    layer.extend(voice::card(s).or_else(|| voice::notice(s)));
    // A brief for variations is easier to check when all of it shows.
    let lines = if !folded && thread.show_full_brief(effective) {
        fit.lines.max(4)
    } else {
        fit.lines
    };
    let prompt = if thread.planning {
        t("What should the team do?").to_owned()
    } else if wet && crate::requests::changes::active(s).is_some() {
        tf("Ask {0} for another go", &[agent_menu::name(s, thread)])
    } else if wet && settings::is_open(s) {
        t("Say what should be different").to_owned()
    } else {
        if thread.sending() {
            tf(
                "Add something for {0}",
                &[&short_label(agent_menu::name(s, thread), 24)],
            )
        } else {
            t("What should change?").to_owned()
        }
    };
    let mut field_kit = k.clone();
    field_kit.metrics.text_area = Some(rune_kit::TextAreaMetrics {
        style: rune::TextStyle {
            size: if wet { 13. } else { k.ty.body.size },
            line_height: if ink().wet.is_some() { 16. } else { 19. },
            ..k.ty.body
        },
        padding: if wet { 8. } else { 3.5 },
    });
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
            queue(s, tx);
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
        .build(&field_kit)
        .px(if wet { 0. } else { 1. })
        .key(COMPOSER);
    let follow_up = ask::follow_up(
        thread.sending(),
        s.chat.can_message(thread),
        thread.has_message(),
        thread.can_steer(&thread.mentions),
    );
    let queue_later = follow_up == Some(FollowUp::SteerOrQueue);
    let action = actions(s, thread, follow_up);
    let recorder = voice::recorder(
        s,
        (!thread.sending()).then(|| action.clone()),
        identity(s, thread).max_w(76.),
    );
    let (meter, tail) = match recorder {
        Some((meter, tail)) => (Some(meter), tail),
        None => (
            None,
            controls(s, thread, fit, layer, height, follow_up, action),
        ),
    };
    let files = images::strip(&thread.mentions.images, width - 24., false);
    let queued = queued_message(thread);
    let warning = thread.access == Access::Off && mentions::has_layer(&thread.draft);
    let scope = (!folded && has_scope(s, thread)).then(|| {
        scope(
            s,
            thread,
            fit.named && (!wet || !selection::visible(s, thread)),
            queue_later,
        )
    });
    let show_text = meter.is_none() || thread.has_draft();
    let mut words = row()
        .key("chat/field")
        .w_full()
        .items_center()
        .min_h(if wet {
            32.
        } else if folded {
            28.
        } else {
            FIELD
        })
        .child(
            field
                .grow(1.)
                .min_w(0.)
                .shrink()
                .opacity(if !show_text || s.chat.dropping {
                    0.
                } else {
                    1.
                }),
        );
    if s.chat.dropping {
        words = words.child(
            row()
                .absolute(0., 0.)
                .h(FIELD)
                .items_center()
                .gap(8.)
                .child(icon(&icons::IMPORT, 16.))
                .child(text(t("Drop files to attach them")).font(k.ty.body)),
        );
    }
    if folded {
        if queue_later {
            words = words.child(queue_button());
        }
        words = words.child(unfold(s, width));
    }
    let voice_line = if show_text {
        meter
    } else {
        words = words.children(meter.map(|m| m.absolute(0., 0.)));
        None
    };
    let top = if folded {
        10.
    } else if wet && scope.is_none() {
        41.
    } else if scope.is_some() {
        11.
    } else {
        17.
    };
    let frame = col()
        .key("chat/composer")
        .w_full()
        .shrink_by(0.)
        .fill(ink().context.ask)
        .preserve_focus_on_press(true)
        .pt(top)
        .pb(if ink().wet.is_some() {
            if folded { 6. } else { 12. }
        } else if folded {
            10.
        } else {
            9.
        })
        .child(light::view(s, thread, width))
        .child(
            col()
                .key("chat/draft")
                .w_full()
                .pl(if wet { 16. } else { 12. })
                .pr(12.)
                .children(scope.map(|el| el.mb(6.)))
                .children(super::handoff::attachment(thread).map(|el| el.mb(8.)))
                .children(files.map(|el| el.mb(8.)))
                .children(queued.map(|el| el.mb(8.)))
                .children(voice_line.map(|el| el.mb(4.)))
                .child(words)
                .children(warning.then(|| {
                    row()
                        .h(32.)
                        .items_center()
                        .gap(6.)
                        .child(icon(&icons::ALERT, 16.).color(k.c.icon_base))
                        .child(
                            text(t("Use Review only to share layers."))
                                .font(k.ty.small)
                                .color(k.c.text_muted)
                                .min_w(0.)
                                .shrink()
                                .wrap(),
                        )
                })),
        )
        .child(tail.mt(if wet {
            37.
        } else if folded {
            12.
        } else {
            8.
        }));
    let frame = if ink().wet.is_some() {
        frame.hit().on_hover_change_any(crate::wet::near)
    } else {
        frame
    };
    if folded { frame } else { frame.min_h(height) }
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
        .help(format!("{} ({})", layer.name, layer.id))
}

pub(super) fn toggle_history(s: &mut Ink, tx: &mut Tx) {
    s.chat.dismiss_menus();
    s.chat.history = !s.chat.history;
    if s.chat.history {
        tx.focus("chat/threads", tx.by_keys());
    } else {
        conversations::focus_active(s, tx);
    }
}
