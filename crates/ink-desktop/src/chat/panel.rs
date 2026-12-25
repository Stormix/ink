use ink_provider::Driver;
use rune::{El, Key, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, Combobox, ComboboxOption, Dialog, Select, SelectAppearance,
    SelectOption, TextArea,
};

use super::{Access, Layer, Thread, Visibility, attach, open, send, timeline};
use crate::{
    icons,
    settings::{self, Panel, prefs, t, tf},
    state::Ink,
    tabs,
    theme::{kit, menu_kit},
    voice,
    widgets::{CONTROL, mini, surface},
};

pub const COMPOSER: &str = "chat/message";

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
    let width = 408f32.min((w - 24.).max(280.));
    let height = (h - 112.).clamp(340., 698.);
    let offset = chat
        .offset
        .unwrap_or([((w - width) / 2. - 18.).max(0.), 0.]);
    let edge = ((w - width) * 0.5 - 6.).max(0.);
    let top = ((h - height) * 0.5 - 6.).max(0.);
    let offset = [offset[0].clamp(-edge, edge), offset[1].clamp(-top, top)];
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
        .on_close(|s: &mut Ink| {
            voice::chat_closed(s);
            s.chat.visibility = Visibility::Hidden;
        });
    // Setting up voice input needs all the room in the smallest window.
    let cramped = height < 440. && voice::is_offering(s);
    if let Some(thread) = chat.threads.first() {
        let body = if chat.history {
            history(s).key("chat/history-view")
        } else {
            col()
                .key("chat/conversation")
                .w_full()
                .h_full()
                .children((!cramped).then(|| providers(s, thread, &mut popup)))
                .child(if cramped {
                    el().grow(1.)
                } else {
                    timeline::messages(s, thread)
                })
                .children(voice::card(s))
                .child(composer(s, thread, &mut popup))
        };
        dialog = dialog
            .header_action(mini(
                "chat/history".into(),
                &icons::HISTORY,
                "History",
                |s, _| s.chat.history = !s.chat.history,
            ))
            .header_action(mini(
                "chat/new".into(),
                &icons::PLUS,
                "New chat",
                |s, tx| {
                    s.chat.fresh(Access::Off, false, false);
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
    let picker = if let Some(parent) = thread.parent {
        Button::new(t("Lead"))
            .variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut Ink| s.chat.switch(parent))
            .build(k)
            .key("chat/lead")
    } else {
        Select::options("chat/provider", options)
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
            .build(&menu_kit(), layer)
    };
    let model = if thread.parent.is_none() && thread.provider.driver == Driver::T3 {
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
            let new = !s
                .chat
                .threads
                .iter()
                .any(|t| t.parent.is_none() && t.provider == provider);
            let planning = s.chat.active().planning;
            let prior = s.chat.active();
            let draft = new.then(|| (std::mem::take(&mut prior.draft), prior.dictation.take()));
            s.chat.choose(&provider);
            if let Some((draft, dictation)) = draft {
                s.chat.active().draft = draft;
                s.chat.active().dictation = dictation;
                s.chat.active().planning = planning;
            }
            tx.focus(COMPOSER, false);
        })
        .build(&menu_kit(), layer)
    } else {
        text(if thread.parent.is_some() {
            format!(
                "{} · {} {}",
                thread.name, thread.provider.name, thread.provider.model
            )
        } else if thread.provider.model.is_empty() {
            t("Default model").to_owned()
        } else {
            thread.provider.model.clone()
        })
        .font(k.ty.small)
        .color(k.c.text_muted)
        .grow(1.)
        .min_w(0.)
        .truncate()
    };
    let follow = thread.grant.as_ref().and_then(|g| {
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
    });
    row()
        .w_full()
        .items_center()
        .gap(8.)
        .px(14.)
        .py(10.)
        .child(picker)
        .child(row().grow(1.).min_w(0.).child(model))
        .children(follow)
        .child(mini(
            "chat/providers".into(),
            &icons::SETTINGS,
            "Manage chat providers",
            manage,
        ))
}

fn composer(s: &Ink, thread: &Thread, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let field = TextArea::new(&thread.draft)
        .label(t("Message"))
        .placeholder(t(if thread.planning {
            "What should the team do?"
        } else {
            "Write a message…"
        }))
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

    let id = thread.id;
    let from_t3 = thread.provider.driver == Driver::T3;
    let action = if thread.sending() {
        Button::new(t("Stop"))
            .variant(ButtonVariant::Neutral)
            .disabled(thread.stopping())
            .on_press(move |s: &mut Ink| s.chat.stop_child(id))
            .build(k)
            .key("chat/stop")
    } else if from_t3 && !ink_provider::t3::connected() {
        super::t3::action(s, "chat/connect")
    } else {
        Button::new(t("Send"))
            .variant(ButtonVariant::Contrast)
            .disabled(
                (thread.draft.text.trim().is_empty() && !voice::is_awaited(s))
                    || !s.chat.can_message(thread),
            )
            .on_press(send)
            .build(k)
            .key("chat/send")
    };
    let send = (!thread.sending()).then(|| action.clone());
    let recorder = voice::recorder(s, send);
    let mut controls = row().w_full().h(CONTROL).items_center().gap(6.);
    if thread.parent.is_none() {
        let planning = thread.planning;
        let access = thread.access;
        if s.server.is_some() && !from_t3 {
            let options = [Access::Off, Access::Review, Access::Propose]
                .map(|a| SelectOption::new(a.label(), t(a.label())));
            controls = controls.child(
                Select::options("chat/access", options)
                    .label(t("Canvas access"))
                    .appearance(SelectAppearance::Field)
                    .width(126.)
                    .menu_min_width(148.)
                    .press_on_return(true)
                    .current(Some(access.label()))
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
            );
        }
        controls = controls.child(
            Button::new(t("Plan"))
                .variant(if planning {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::GhostMuted
                })
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    s.chat.fresh(access, !planning, true);
                    tx.focus(COMPOSER, false)
                })
                .build(k)
                .key("chat/plan")
                .a11y_selected(planning)
                .help(t(
                    "Ask for a team plan. The lead can inspect the canvas only when shared.",
                )),
        )
    } else if !from_t3 {
        controls = controls.child(
            text(t(thread.access.label()))
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
    }
    let mut scope = row().w_full().items_center().gap(6.).min_h(24.);
    if from_t3 {
        scope = scope.child(
            text(t("T3 Code · Scratch"))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .shrink()
                .truncate(),
        );
    } else if let Some(attached) = &thread.attachment {
        scope = scope.child(attachment(attached)).child(mini(
            "chat/remove".into(),
            &icons::CLOSE,
            "Remove attachment",
            |s, _| s.chat.active().attachment = None,
        ))
    } else if thread.access != Access::Off && s.single().is_some() {
        scope = scope.child(
            k.interactive(
                row()
                    .key("chat/attach")
                    .items_center()
                    .gap(5.)
                    .px(4.)
                    .h(24.)
                    .radius(k.radius.sm),
            )
            .role("button")
            .label(t("Attach selected layer"))
            .keyboard_focus_only()
            .on_press(attach)
            .child(icon(&icons::PLUS, 14.).color(k.c.icon_muted))
            .child(text(t("Attach selection")).font(k.ty.small_medium)),
        )
    } else if thread.planning {
        scope = scope.child(
            text(t("Planning"))
                .font(k.ty.small_medium)
                .color(k.c.text_muted),
        );
    }
    scope = scope.child(el().grow(1.)).child(timeline::usage(thread));
    col()
        .w_full()
        .gap(7.)
        .px(14.)
        .pt(6.)
        .pb(12.)
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .child(scope)
        .children(timeline::usage_details(thread))
        .child(field)
        .children(voice::notice(s))
        .child(recorder.unwrap_or_else(|| {
            controls
                .child(el().grow(1.))
                .child(voice::button(s))
                .child(action)
        }))
}
pub(super) fn attachment(layer: &Layer) -> El {
    let k = &*kit();
    row()
        .min_w(0.)
        .shrink()
        .gap(6.)
        .items_center()
        .children(layer.image.as_ref().map(|img| {
            el().size(22., 22.)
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
        let title = thread.turns.first().map_or_else(
            || {
                if thread.draft.text.is_empty() {
                    t("New chat")
                } else {
                    &thread.draft.text
                }
            },
            |turn| turn.prompt.as_str(),
        );
        let meta = if thread.sending() {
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
                    thread.name,
                    t(meta),
                    t(thread.access.label())
                ))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
            ),
        )
    }
    col()
        .w_full()
        .h_full()
        .child(text(t("Chat history")).font(k.ty.ui_medium).px(18.).pt(10.))
        .child(k.scroll_bar(list))
}
