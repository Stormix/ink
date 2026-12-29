use ink_provider::Driver;
use rune::{Drag, El, Key, Phase, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Menu, MenuItem, Placement, Select, SelectOption, TextArea,
};

use super::{
    Access, Delivery, Layer, Thread, compose, conversation_shown, conversations, images, mentions,
    place::{self, GAP, LINE},
    previews, selection, send, timeline,
};
use crate::{
    extensions, icons,
    icons::icon,
    settings::{self, Panel, Section, t, tf},
    state::Ink,
    theme::{ink, kit, menu_kit},
    voice,
    widgets::{dot, mini, surface},
};

pub const COMPOSER: &str = "chat/message";
/// The height of the row of controls under the message.
pub const CONTROLS: f32 = 32.;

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
    let (below, lines) = if s.layers_open {
        let below = s.view.size[1] - place.bottom + message_box_height(s);
        (below, place::lines(place.column()))
    } else {
        let [_, width] = place.card(&s.dock());
        let spare = if place::is_roomy(width) { 28. } else { 0. };
        (
            place::ABOVE_TOOLS + INNER + message_box_height(s) - spare,
            CARD_LINES,
        )
    };
    // About how many lines the message has, because it grows into the menu's room.
    let text = s.chat.threads.first().map_or(0, |t| t.draft.text.len());
    let grown = (text / 32).min(lines - 1) as f32 * 17.;
    let room = s.view.size[1] - below - grown - 2. * MARGIN;
    room.min(most).max(180.)
}

/// How much of the canvas the chat card covers above the toolbar, while the left panel is hidden.
pub fn card_height(s: &Ink) -> f32 {
    if s.layers_open || !super::composer_shown(s) {
        0.
    } else if conversation_shown(s) {
        let [_, width] = s.place().card(&s.dock());
        open_height(s, width) + GAP
    } else {
        LINE + GAP
    }
}

fn open_height(s: &Ink, width: f32) -> f32 {
    let [least, most] = s.place().card_heights(width);
    if is_reviewing(s) {
        // Both pictures of an edit need the room.
        return most;
    }
    let saved = settings::prefs().chat_height.unwrap_or(least);
    saved.clamp(least, most)
}

fn is_reviewing(s: &Ink) -> bool {
    let thread = s.chat.threads.first();
    !s.chat.history && thread.is_some_and(|thread| timeline::is_reviewing(s, thread))
}

fn divider(s: &Ink, width: f32) -> El {
    let k = &*kit();
    let height = open_height(s, width);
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
fn header(s: &Ink, layer: &mut Vec<El>, width: f32, card: bool) -> El {
    const INSET: f32 = 8.;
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
            let mut room = width - 3. * INSET - PAIR;
            if card {
                room -= 2. * HEADER_BUTTON + SEPARATOR + INSET;
            }
            conversations::strip(s, thread, room, card, new_chat())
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
    if card {
        let fold = header_button(
            "chat/fold",
            &icons::CHEVRON_DOWN,
            "Fold chat",
            super::toggle,
        );
        header = header.child(fold.mr(INSET));
    }
    header = header.child(leading).child(
        row()
            .ml(INSET)
            .gap(BUTTON_GAP)
            .child(super::comments::button(s, layer))
            .children(history),
    );
    if card {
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
    let header = header(s, layer, width, card);
    let height = height - 42.;
    let body = if let Some(thread) = chat.threads.first() {
        if chat.history {
            history(s).key("chat/history-view")
        } else if let Some(review) = timeline::active_review(s, thread, height) {
            review
        } else {
            let setup = voice::card(s);
            let cramped =
                setup.is_some() && (height < 180. || (height < 350. && voice::is_offering(s)));
            let mut conversation = col().key("chat/conversation").w_full().grow(1.).min_h(0.);
            if cramped {
                conversation = conversation.child(
                    k.scroll_bar(
                        col()
                            .key("chat/setup")
                            .grow(1.)
                            .min_h(0.)
                            .pt(8.)
                            .scroll(ScrollSpec::default())
                            .children(setup),
                    ),
                );
            } else {
                conversation = conversation
                    .child(agent_tabs(s, thread, layer, width))
                    .child(timeline::messages(s, thread, width, height))
                    .children(setup);
            }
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
    /// The field and its buttons share one row.
    line: bool,
    /// The controls have room for canvas access.
    roomy: bool,
    /// In the chat card, which has its own surface.
    card: bool,
    /// Says which conversation gets the message, because it isn't on screen.
    named: bool,
}

/// Whether the message box can take one line, because nobody writes in it.
fn is_quiet(s: &Ink, thread: &Thread) -> bool {
    !thread.draft.focused
        && s.chat.picker.is_none()
        && !s.chat.access_open
        && !thread.has_draft()
        && thread.queued.is_none()
        && !voice::is_awaited(s)
        && voice::notice(s).is_none()
}

/// How high the message box under the left panel is, while its message has one line.
pub fn message_box_height(s: &Ink) -> f32 {
    let Some(thread) = s.chat.threads.first() else {
        return LINE;
    };
    let column = s.place().column();
    let short = s.layers_open && place::is_short(column);
    if s.chat.show_agent_footer(thread) || short && is_quiet(s, thread) {
        return LINE;
    }
    let pictures = !thread.mentions.images.is_empty();
    place::full_height(pictures, thread.queued.is_some())
}

/// The message box under the left panel, where `column` is the height of both.
pub fn message_box(s: &Ink, layer: &mut Vec<El>, width: f32, column: f32) -> El {
    let Some(thread) = s.chat.threads.first() else {
        return nobody(s);
    };
    if s.chat.show_agent_footer(thread) {
        return calm("chat/agent-status").children(agent_footer(s, thread, layer));
    }
    let fit = Fit {
        width,
        lines: place::lines(column),
        line: place::is_short(column) && is_quiet(s, thread),
        roomy: false,
        card: false,
        named: !conversation_shown(s) || s.chat.history,
    };
    images::target(composer(s, thread, layer, fit)).on_key_preview(conversations::cycle)
}

/// One row in place of a message box.
fn calm(key: &'static str) -> El {
    surface(
        row()
            .key(key)
            .w_full()
            .h(LINE)
            .shrink_by(0.)
            .pl(16.)
            .pr(8.)
            .gap(8.)
            .items_center(),
    )
}

fn nobody(s: &Ink) -> El {
    let k = &*kit();
    let row = calm("chat/composer");
    let words = |words: &str| {
        text(t(words).to_owned())
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .grow(1.)
            .min_w(0.)
            .truncate()
    };
    if s.ext.settings.t3.scanning {
        return row
            .child(icon(&icons::REFRESH_PAGE, 16.).color(k.c.icon_muted))
            .child(words("Looking for providers…"));
    }
    row.child(words("No provider yet")).child(
        Button::new(t("Add provider"))
            .variant(ButtonVariant::Contrast)
            .on_press(manage)
            .build(k)
            .key("chat/add")
            .h(BUTTON),
    )
}

/// Chat above the toolbar while the left panel is hidden, folded to one line or with its
/// conversation.
pub fn card(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    if s.layers_open || !super::composer_shown(s) {
        return None;
    }
    let at = s.place();
    let [x, width] = at.card(&s.dock());
    let open = conversation_shown(s);
    let pin = |card: El| card.pin(Some(x), None, None, Some(place::ABOVE_TOOLS));
    let thread = s.chat.threads.first();
    let footer = thread.filter(|thread| s.chat.show_agent_footer(thread));
    if !open {
        let Some(thread) = thread.filter(|_| footer.is_none()) else {
            let row = match footer {
                Some(thread) => {
                    let mut row = calm("chat/agent-status").pl(8.).child(unfold(s, width));
                    row = row.children(agent_footer(s, thread, layer));
                    row
                }
                None => nobody(s),
            };
            return Some(pin(row.w(width)));
        };
        let fit = Fit {
            width,
            lines: 3,
            line: true,
            roomy: false,
            card: true,
            named: false,
        };
        let line = images::target(composer(s, thread, layer, fit));
        return Some(pin(line.w(width).on_key_preview(conversations::cycle)));
    }
    let k = &*kit();
    let height = open_height(s, width);
    let roomy = place::is_roomy(width);
    let below = match (thread, footer) {
        (_, Some(thread)) => row()
            .key("chat/agent-status")
            .w_full()
            .h(LINE)
            .px(12.)
            .gap(8.)
            .items_center()
            .border_sides([1., 0., 0., 0.], k.c.border_base)
            .children(agent_footer(s, thread, layer)),
        (Some(thread), None) => {
            let fit = Fit {
                width: width - 2. * INNER,
                lines: CARD_LINES,
                line: false,
                roomy,
                card: true,
                named: s.chat.history,
            };
            col()
                .w_full()
                .px(INNER)
                .pb(INNER)
                .shrink_by(0.)
                .on_key_preview(conversations::cycle)
                .child(images::target(composer(s, thread, layer, fit)))
        }
        (None, None) => nobody(s),
    };
    let rest = height - INNER - if roomy { 86. } else { 114. };
    // A growing message takes from the conversation, then pushes the card up.
    let main = main(s, layer, width, rest, true).min_h(42. + 64.);
    Some(pin(surface(
        col()
            .key("chat-card")
            .w(width)
            .min_h(height)
            .max_h(at.card_most()),
    )
    .clip_rounded(k.radius.xl)
    .child(main)
    .child(below)
    .children((!is_reviewing(s)).then(|| divider(s, width)))))
}

/// Buttons in a message box, as high as Send.
const BUTTON: f32 = 30.;
/// The field while its message has one line.
const FIELD: f32 = 34.;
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
            .h(24.)
            .px(4.)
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
    .skin_with(|skin| skin.fill(kit().c.layer_03))
    .disabled(thread.stopping())
    .on_press(move |s: &mut Ink, tx: &mut Tx| {
        s.chat.stop_child(id);
        if s.chat.active().parent.is_none() {
            tx.focus(COMPOSER, false);
        }
    })
    .build(k)
    .key("chat/stop")
    .h(BUTTON)
}

/// What stands in for the message box of a teammate that can't receive messages.
fn agent_footer(s: &Ink, thread: &Thread, layer: &mut Vec<El>) -> Vec<El> {
    let k = &*kit();
    let parent = thread.lead();
    let action = if thread.sending() {
        stop_button(thread, k)
    } else {
        Button::new(t("Back to lead"))
            .variant(ButtonVariant::Neutral)
            .skin_with(|skin| skin.fill(kit().c.layer_03))
            .on_press(move |s: &mut Ink| s.chat.switch(parent))
            .build(k)
            .key("chat/back-to-lead")
            .h(BUTTON)
    };
    let model = super::picker::label(&s.ext.settings.t3, &thread.provider);
    let mut footer = Vec::new();
    if conversation_shown(s) {
        footer.extend(timeline::latest(thread, true));
    }
    footer.push(
        text(&model)
            .font(k.ty.small_medium)
            .grow(1.)
            .min_w(0.)
            .shrink()
            .truncate()
            .help_when_truncated(model),
    );
    footer.push(
        text(t(thread.scope(&s.access).label()))
            .font(k.ty.small)
            .color(k.c.text_muted),
    );
    footer.extend(timeline::usage(thread, layer));
    footer.extend(follow_button(s, thread));
    footer.push(action);
    footer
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
        .flat_map(|plan| &plan.tasks)
        .filter_map(|task| s.chat.find(task.child?))
        .collect();
    if thread.parent.is_some() && !children.iter().any(|c| c.id == thread.id) {
        children.push(thread);
    }
    let limit = if width < 360. { 1 } else { 2 };
    let overflow = children.len() > limit;
    if overflow
        && let Some(i) = children.iter().position(|child| child.id == thread.id)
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
    let leader = lead.actor(s);
    let mut lead_tab = row().key("chat/lead-tab").h(35.).items_center();
    if active {
        lead_tab = lead_tab
            .border_sides([0., 0., 2., 0.], k.c.border_focus)
            .gap(8.)
            .px(6.)
            .child(leader.mark())
            .child(text(t("Lead")).font(k.ty.ui_medium))
            .help(leader.name);
    } else {
        let id = lead.id;
        lead_tab = lead_tab.child(
            k.interactive(
                row()
                    .key("chat/lead")
                    .h(32.)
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
            .child(leader.mark())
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
            .h(35.)
            .items_center()
            .gap(6.)
            .px(6.);
        if current {
            tab = tab.border_sides([0., 0., 2., 0.], k.c.border_focus);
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
                .child(actor.mark())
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
            .build(&menu_kit(), layer),
        );
    }
    tabs
}

fn composer(s: &Ink, thread: &Thread, layer: &mut Vec<El>, fit: Fit) -> El {
    let k = &*kit();
    let Fit { width, line, .. } = fit;
    let compact = width < 365.;
    let narrow = width < 320.;
    let effective = thread.scope(&s.access);
    let limited = thread.limited(&s.access);
    let variation = thread.variation_request(effective);
    // A brief for variations is easier to check when all of it shows.
    let lines = match thread.show_full_brief(effective) {
        true => fit.lines.max(4),
        false => fit.lines,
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
                        .skin_with(|skin| skin.fill(kit().c.layer_03))
                        .on_press(send)
                        .build(k)
                        .key(if steer { "chat/steer" } else { "chat/queue" })
                        .h(BUTTON)
                        .help(t(if !steer {
                            "Send after this reply (Enter)"
                        } else if cfg!(target_os = "macos") {
                            "Steer this reply (Enter). Queue for later (⌘Enter)."
                        } else {
                            "Steer this reply (Enter). Queue for later (Ctrl+Enter)."
                        }))
                }),
            )
            .child(stop_button(thread, k))
    } else {
        let enabled = (thread.has_message() || voice::is_awaited(s))
            && s.chat.can_message(thread)
            && (!from_t3 || ink_provider::t3::connected());
        let (label, help) = variation.unwrap_or(("Send", "Send (Enter)"));
        let button = row()
            .key("chat/send")
            .role("button")
            .label(t(label))
            .help(t(help))
            .h(30.)
            .min_w(30.)
            .px(if variation.is_some() { 10. } else { 0. })
            .gap(4.)
            .radius(k.radius.sm)
            .center()
            .aria_disabled(!enabled);
        let (button, fg) = if enabled {
            (
                crate::widgets::accent_button(button)
                    .keyboard_focus_only()
                    .on_press(send),
                rune_kit::legible_on_all(k.c.submit_fg, &[k.c.bg_accent], 4.5),
            )
        } else {
            let off = button
                .fill(k.c.surface_disabled)
                .border(1., k.c.border_strong);
            (off, ink().context.text_off)
        };
        button
            .children(variation.map(|_| text(t(label)).font(k.ty.small_medium).color(fg)))
            .child(icon(&icons::UP, 16.).color(fg))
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
            .gap(6.)
            .px(6.)
            .radius(k.radius.sm);
        plan = if planning {
            plan.fill(ink().row)
        } else {
            k.interactive(plan)
        };
        let tone = if planning {
            ink().on_row
        } else {
            k.c.text_base
        };
        if !compact {
            plan = plan.child(icon(&icons::PLAN, 16.).color(tone));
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
            plan.role("button")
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
        let or_limited = |detail| if limited { "Limited by Agents" } else { detail };
        let options = [
            (Access::Edit, or_limited("Edits apply at once")),
            (Access::Propose, or_limited("You approve each edit")),
            (Access::Review, "View the canvas"),
            (Access::Off, "Keep the canvas private"),
        ];
        let mut trigger = Select::options("chat/access", Vec::<SelectOption>::new())
            .label(t("Canvas access"))
            .control_size(ControlSize::Small)
            .current_label(Some(t(effective.label())))
            .open(s.chat.access_open);
        if !narrow {
            trigger = trigger.icon(if effective == Access::Review {
                &icons::EYE
            } else {
                &icons::SHIELD
            });
        }
        let trigger = trigger
            .trigger(&menu_kit())
            .help(t("Changing canvas access starts a new conversation."));
        let mut menu = Menu::new("chat/access")
            .label(t("Canvas access"))
            .trigger(trigger)
            .placement(Placement::TopEnd)
            // Any wider than the message box, it would go over the browser.
            .min_width((width - 12.).min(272.))
            .open(s.chat.access_open)
            .on_toggle(|s: &mut Ink| s.chat.access_open = !s.chat.access_open)
            .on_close(|s: &mut Ink| s.chat.access_open = false)
            .group_label(t("Changing access starts a new chat"));
        for (level, detail) in options {
            menu = menu.item(
                MenuItem::new(t(level.label()))
                    .key(level.label())
                    .description(t(detail))
                    .checked(level == effective)
                    .disabled(limited && level >= Access::Propose)
                    .on_select_tx(move |s: &mut Ink, tx| {
                        s.chat.access_open = false;
                        if level == access {
                            return;
                        }
                        if level >= Access::Propose {
                            settings::change(|p| p.chat_edits = level == Access::Edit);
                        }
                        s.chat.fresh(level, planning, true);
                        tx.focus(COMPOSER, false)
                    }),
            );
        }
        Some(menu.build(&menu_kit(), layer))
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
                tx.focus_when_shown("permissions/access", tx.by_keys());
            }
        })
        .build(k)
        .key("chat/permissions")
    });

    let scope = if from_t3 {
        Some(
            text(t("T3 Code Scratch"))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
    } else {
        None
    };
    let seen = conversation_shown(s);
    let latest =
        timeline::latest(thread, narrow || from_t3 || follow.is_some() || limited).filter(|_| seen);
    // A roomy card has no such row, and gets none so that selecting never moves the conversation.
    let (chip, chip_beside) = match line {
        true => (None, None),
        false => {
            let chip = selection::chip(s, thread, true);
            if fit.roomy { (None, chip) } else { (chip, None) }
        }
    };
    let title = fit.named.then(|| {
        let title = thread.title_beside_draft();
        row()
            // Gives way to the selection beside it, down to its icon.
            .min_w(16.)
            .shrink()
            .items_center()
            .gap(6.)
            .child(icon(&icons::MESSAGE, 16.).color(k.c.icon_muted).shrink_by(0.))
            .children((!narrow || chip.is_none()).then(|| {
                text(&title)
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted)
                    .min_w(0.)
                    .shrink()
                    .truncate()
            }))
            .help(tf("Goes to {0}", &[&title]))
    });
    let (access_row, access_control) = match fit.roomy {
        true => (None, access_button),
        false => (access_button, None),
    };
    let crowded = follow.is_some() || limit_link.is_some();
    let has_scope = title.is_some()
        || chip.is_some()
        || scope.is_some()
        || follow.is_some()
        || limit_link.is_some()
        || access_row.is_some()
        || latest.is_some();
    let scope = (has_scope && !line).then(|| {
        row()
            .key("chat/scope")
            .w_full()
            .items_center()
            .gap(6.)
            .pl(8.)
            .pr(4.)
            .h(24.)
            .children(latest)
            .children(title)
            // The conversation shortens first, unless there is more in this row.
            .children(chip.map(|chip| if crowded { chip } else { chip.shrink_by(0.) }))
            .children(scope.filter(|_| !fit.named))
            .child(el().grow(1.))
            .children(follow)
            .children(limit_link)
            .children(access_row)
    });
    let border = if s.chat.dropping {
        k.c.border_focus
    } else if thread.draft.focused {
        k.c.border_strong
    } else {
        k.c.border_base
    };
    // The field keeps its place among the rows, so it keeps the keyboard when they change.
    let mut words = row()
        .key("chat/field")
        .w_full()
        .items_start()
        .child(field.grow(1.).min_w(0.).shrink());
    let mut tail = recorder;
    if line {
        if tail.is_none() {
            words = words.items_end().gap(2.).child(
                row()
                    .items_center()
                    .h(FIELD)
                    .gap(6.)
                    .shrink_by(0.)
                    .children(fit.card.then(|| line_status(s, thread, width)).flatten())
                    .child(images::button())
                    .children(voice::button(s))
                    .child(action),
            );
        }
        if fit.card {
            // The button stays beside the last line of a growing message.
            words = words.pl(28.).child(unfold(s, width).pin(
                Some(0.),
                None,
                None,
                Some((FIELD - 28.) / 2.),
            ));
        }
    } else {
        words = words
            .children(chip_beside.map(|chip| chip.mt((FIELD - 22.) / 2.).mr(4.)))
            .children(timeline::usage(thread, layer));
        tail = tail.or_else(|| {
            Some(
                controls
                    .children(access_control)
                    .children(voice::button(s))
                    .child(action),
            )
        });
    }
    // Its controls keep the keyboard in the field, or a box that folds without it would move them
    // before the press ends.
    let frame = col()
        .w_full()
        .key("chat/composer")
        .px(8.)
        .preserve_focus_on_press(true);
    let mut frame = match (line, fit.card) {
        (false, true) => frame
            .radius(k.radius.sm)
            .fill(ink().context.ask)
            .border(1., border),
        _ => surface(frame)
            .fill(ink().context.ask)
            .border(1., border)
            .shrink_by(0.),
    };
    frame = if line {
        frame.min_h(LINE).py(6.).justify_center()
    } else {
        frame.py(8.).min_h(if fit.roomy { 86. } else { 114. })
    };
    frame
        .gap(4.)
        .children(queued_message(thread))
        .children(scope)
        .children(images::strip(&thread.mentions.images, width - 16., false))
        .child(words)
        .children(
            (access == Access::Off && mentions::has_layer(&thread.draft)).then(|| {
                text(t("Choose Review only to share tagged layers."))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
            }),
        )
        .children(voice::notice(s))
        .children(tail)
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
        .px(8.)
        .py(8.)
        .gap(4.)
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
                    .px(8.)
                    .py(8.)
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
                        thread
                            .turns
                            .last()
                            .map_or_else(|| thread.actor(s), |turn| turn.actor(s))
                            .mark(),
                    )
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
                    "{}, {}, {}",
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
