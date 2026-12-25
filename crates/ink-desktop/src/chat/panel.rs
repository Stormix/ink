use ink_provider::Driver;
use rune::{El, Key, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, Checkbox, Combobox, ComboboxOption, Dialog, Select, SelectAppearance,
    SelectOption, TextArea,
};

use super::{Run, Thread, Visibility, open, send, t3};
use crate::{
    icons,
    settings::{self, Panel, prefs, t, tf},
    state::Ink,
    tabs,
    theme::{kit, menu_kit},
    widgets::{mini, surface},
};

pub(super) const COMPOSER: &str = "chat/message";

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
    let width = 392f32.min((w - 32.).max(260.));
    let height = (h - 156.).clamp(312., 660.);
    let offset = chat
        .offset
        .unwrap_or([((w - width) / 2. - 18.).max(0.), 0.]);
    let title = tf("Chat · {0}", &[tabs::title(s, s.tab_id)]);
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
        .on_close(|s: &mut Ink| s.chat.visibility = Visibility::Hidden);
    if let Some(thread) = chat.threads.first() {
        let body = col()
            .w_full()
            .h_full()
            .child(providers(s, thread, &mut popup))
            .child(messages(s, thread))
            .child(composer(s, thread));
        dialog = dialog
            .header_action(mini(
                "chat/new".into(),
                &icons::PLUS,
                "New chat",
                |s, tx| {
                    s.chat.active().reset();
                    tx.focus(COMPOSER, false);
                },
            ))
            .child(body);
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
        .build(k, layer);
    layer.extend(popup);
}

fn providers(s: &Ink, thread: &Thread, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let p = prefs();
    let t3 = &s.ext.settings.t3;
    let local = p
        .providers
        .iter()
        .map(|p| SelectOption::new(p.id.as_str(), p.name.as_str()));
    let options = local.chain(t3.entries.iter().map(|e| {
        SelectOption::new(&e.provider.id, &e.provider.name)
            .group(t("T3 Code"))
            .detail(e.provider.id.trim_start_matches("t3:"))
    }));
    let picker = Select::options("chat/provider", options)
        .label(t("Provider"))
        .appearance(SelectAppearance::Field)
        .width(172.)
        .menu_min_width(300.)
        .press_on_return(true)
        .current(Some(&thread.provider.id))
        .open_state(&s.chat.picker, |s: &mut Ink| &mut s.chat.picker)
        .on_choose(|s: &mut Ink, id, tx| {
            if let Some(provider) = s
                .ext
                .settings
                .t3
                .all(&prefs().providers)
                .find(|p| p.id == id)
            {
                s.chat.select(provider);
                tx.focus(COMPOSER, false);
            }
        })
        .build(&menu_kit(), layer);
    let model = if thread.provider.driver == Driver::T3 {
        let options: Vec<_> = if s.chat.model.is_open() {
            t3.models(&thread.provider.id)
                .iter()
                .map(|model| ComboboxOption::new(model, model))
                .collect()
        } else {
            Vec::new()
        };
        Combobox::new("chat/model", &s.chat.model, &options, |s: &mut Ink| {
            &mut s.chat.model
        })
        .label(t("Model"))
        .search_placeholder(t("Search models"))
        .empty_message(t("No models found"))
        .current(Some(&thread.provider.model))
        .current_label(Some(&thread.provider.model))
        .fill()
        .menu_min_width(272.)
        .on_choose(|s, model, tx| {
            let mut provider = s.chat.active().provider.clone();
            provider.model = model.into();
            let new = !s.chat.threads.iter().any(|t| t.provider == provider);
            let draft = new.then(|| std::mem::take(&mut s.chat.active().draft));
            s.chat.choose(&provider);
            if let Some(draft) = draft {
                s.chat.active().draft = draft;
            }
            tx.focus(COMPOSER, false);
        })
        .build(&menu_kit(), layer)
    } else {
        text(thread.provider.model.clone())
            .font(k.ty.small)
            .color(k.c.text_muted)
            .truncate()
    };
    row()
        .w_full()
        .items_center()
        .gap(8.)
        .px(14.)
        .py(10.)
        .child(picker)
        .child(row().grow(1.).min_w(0.).child(model))
        .child(mini(
            "chat/providers".into(),
            &icons::SETTINGS,
            "Manage chat providers",
            manage,
        ))
}

fn messages(s: &Ink, thread: &Thread) -> El {
    let k = &*kit();
    let mut messages = col()
        .key(format!("chat/history/{}", thread.provider.id))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(16.)
        .py(12.)
        .gap(16.)
        .scroll(ScrollSpec::stick_bottom());
    if thread.turns.is_empty() {
        let detail = if thread.provider.driver == Driver::T3 {
            "T3 Code saves this chat in Scratch and controls which tools the agent can use."
        } else if thread.canvas {
            "This provider can use Ink tools in this tab. Manage access in Agents."
        } else {
            "Ink sends your messages without the design. Turn on canvas tools to share this tab."
        };
        messages = messages.child(
            col()
                .w_full()
                .gap(6.)
                .child(
                    text(tf("Message {0}", &[&thread.provider.name]))
                        .font(k.ty.ui_medium)
                        .wrap_anywhere(),
                )
                .child(text(t(detail)).font(k.ty.ui).color(k.c.text_muted).wrap()),
        );
    }
    for turn in &thread.turns {
        messages = messages.child(
            row().w_full().pl(30.).child(el().grow(1.)).child(
                col()
                    .shrink()
                    .px(12.)
                    .py(9.)
                    .radius(k.radius.lg)
                    .fill(k.c.layer_02)
                    .child(
                        text(turn.prompt.clone())
                            .font(k.ty.ui)
                            .wrap_anywhere()
                            .selectable(true),
                    ),
            ),
        );
        if !turn.reply.is_empty() {
            messages = messages.child(
                col()
                    .w_full()
                    .gap(5.)
                    .child(
                        text(&thread.provider.name)
                            .font(k.ty.small_medium)
                            .color(k.c.text_muted)
                            .truncate(),
                    )
                    .child(
                        text(turn.reply.clone())
                            .font(k.ty.ui)
                            .wrap_anywhere()
                            .selectable(true),
                    ),
            );
        }
    }
    match &thread.run {
        Run::Sending(_) if thread.stopping() => {
            messages = messages.child(
                text(t("Stopping in T3 Code…"))
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            )
        }
        Run::Sending(_) => {
            messages = messages.child(
                text(t(thread.status.as_deref().unwrap_or("Replying…")))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap(),
            )
        }
        Run::Stopped => {
            messages = messages.child(
                text(t("Stopped. Your next message starts a new chat."))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap(),
            );
        }
        Run::Failed(message) => {
            messages = messages.child(
                col()
                    .w_full()
                    .gap(4.)
                    .child(
                        text(message.clone())
                            .font(k.ty.ui)
                            .color(k.c.danger.fg)
                            .wrap_anywhere()
                            .selectable(true),
                    )
                    .child(
                        text(t("Your next message starts a new chat."))
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .wrap(),
                    ),
            )
        }
        _ => {}
    }
    if thread.provider.driver == Driver::T3 && !ink_provider::t3::connected() {
        let state = &s.ext.settings.t3;
        messages = messages.child(
            text(state.hint())
                .font(k.ty.ui)
                .color(if state.error.is_some() {
                    k.c.danger.fg
                } else {
                    k.c.text_muted
                })
                .wrap(),
        );
    }
    k.scroll_bar(messages)
}

fn composer(s: &Ink, thread: &Thread) -> El {
    let k = &*kit();
    let field = TextArea::new(&thread.draft)
        .label(t("Message"))
        .placeholder(t("Write a message…"))
        .width(None)
        .auto_grow(2, 5)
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
    let access = match (thread.canvas, s.access.usual_level()) {
        (false, _) => "Canvas tools",
        (true, ink_agent::Level::Edit) => "Canvas tools · Can edit",
        (true, ink_agent::Level::Review) => "Canvas tools · Review",
    };
    let from_t3 = thread.provider.driver == Driver::T3;
    let canvas = if from_t3 {
        text(t("T3 Code · Scratch"))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .truncate()
    } else {
        Checkbox::new(thread.canvas)
        .label(t(access))
        .disabled(thread.sending() || s.server.is_none())
        .on_toggle(|s: &mut Ink| {
            let thread = s.chat.active();
            let enable = !thread.canvas;
            thread.reset();
            thread.canvas = enable;
        })
        .build(k)
        .key("chat/canvas")
        .help(t("Changing access starts a new chat. New connections use the default in Agent permissions."))
    };
    let action = if thread.sending() {
        Button::new(t("Stop"))
            .variant(ButtonVariant::Neutral)
            .disabled(thread.stopping())
            .on_press(|s: &mut Ink| s.chat.active().stop())
            .build(k)
            .key("chat/stop")
    } else if from_t3 && !ink_provider::t3::connected() {
        t3::action(s, "chat/connect")
    } else {
        Button::new(t("Send"))
            .variant(ButtonVariant::Contrast)
            .disabled(thread.draft.text.trim().is_empty())
            .on_press(send)
            .build(k)
            .key("chat/send")
    };
    col()
        .w_full()
        .gap(10.)
        .px(14.)
        .pt(8.)
        .pb(14.)
        .child(field)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.)
                .child(canvas)
                .child(el().grow(1.))
                .child(action),
        )
}
