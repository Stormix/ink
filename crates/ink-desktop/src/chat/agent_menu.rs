use super::{
    Access, COMPOSER, Thread, panel,
    picker::{self, Page, Picker},
    timeline,
};
use crate::{
    extensions, icons,
    icons::icon,
    settings::{self, Panel, Section, t, tf},
    state::Ink,
    theme::{ink, kit, menu_kit},
    widgets::keyboard_button,
};
use rune::{El, Icon, Key, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Placement, Popover};

const CONTENT: &str = "chat/agent-settings";

pub(super) fn name<'a>(s: &'a Ink, thread: &'a Thread) -> &'a str {
    let actor = thread.actor(s);
    if actor.name == "Claude Code" && thread.provider.name == actor.name {
        "Claude"
    } else {
        actor.name
    }
}

pub(super) fn mark(s: &Ink, thread: &Thread) -> El {
    thread
        .actor(s)
        .mark()
        .size(20., 8.)
        .help_anchor("chat/composer")
        .help_above()
}

pub(super) fn close(s: &mut Ink, tx: &mut Tx) {
    s.chat.picker = None;
    tx.focus(COMPOSER, false);
}

fn open(s: &mut Ink, page: Page, tx: &mut Tx) {
    s.chat.dismiss_menus();
    if let Some(thread) = s.chat.threads.first() {
        s.chat.picker = Some(Picker::new(thread, page));
        tx.focus_next_in(CONTENT, tx.by_keys());
    }
}

pub(super) fn near_limit(thread: &Thread) -> Option<El> {
    let percent = timeline::usage_percent(thread).filter(|p| *p >= 90)?;
    let k = &*kit();
    Some(
        keyboard_button(k.interactive(row().h(28.).px(4.).center()))
            .key("chat/usage")
            .role("button")
            .label(tf("Context window {0}% used", &[&percent.to_string()]))
            .help(t("Context and usage"))
            .help_anchor("chat/composer")
            .help_above()
            .child(
                text(format!("{percent}%"))
                    .font(k.ty.mono)
                    .color(k.c.text_base),
            )
            .on_press(|s: &mut Ink, tx: &mut Tx| {
                if s.chat
                    .picker
                    .as_ref()
                    .is_some_and(|p| matches!(p.page, Page::NearLimit))
                {
                    close(s, tx);
                } else {
                    open(s, Page::NearLimit, tx);
                }
            }),
    )
}

pub(super) fn button(s: &Ink, thread: &Thread, layer: &mut Vec<El>, width: f32) -> El {
    let k = &*kit();
    let picker = s.chat.picker.as_ref().filter(|p| p.thread == thread.id);
    let access = thread.scope(&s.access);
    let status = match access {
        Access::Edit => None,
        Access::Propose => Some(&icons::SHIELD),
        Access::Review => Some(&icons::EYE),
        Access::Off => Some(&icons::LOCK),
    };
    let model = picker::label(&s.ext.settings.t3, &thread.provider);
    let who = thread.actor(s).name;
    let hint = if thread.provider.driver == ink_provider::Driver::T3 {
        format!(
            "{who}, {model}, {}, {}",
            t(access.label()),
            t("T3 Code Scratch")
        )
    } else {
        format!("{who}, {model}, {}", t(access.label()))
    };
    let compact = width < 110.;
    let mut trigger = row()
        .w_full()
        .h(28.)
        .px(if compact { 0. } else { 4. })
        .gap(if compact { 2. } else { 4. })
        .items_center()
        .children(status.map(|glyph| {
            icon(glyph, 14.)
                .color(k.c.icon_base)
                .help(t(access.label()))
                .help_anchor("chat/composer")
                .help_above()
        }))
        .child(mark(s, thread))
        .child(
            text(name(s, thread))
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(icon(&icons::CHEVRON_DOWN, 12.).color(k.c.icon_muted));
    if picker.is_some() {
        trigger = trigger.fill(k.c.hover);
    } else {
        trigger = trigger
            .help(&hint)
            .help_anchor("chat/composer")
            .help_above();
    }
    let trigger = keyboard_button(k.interactive(trigger))
        .role("button")
        .label(hint)
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            if s.chat.picker.is_some() {
                close(s, tx)
            } else {
                open(s, Page::Agent, tx)
            }
        });
    let mut popup = Popover::new("chat/model")
        .content_key(CONTENT)
        .label(t("Agent settings"))
        .trigger(trigger)
        .open(picker.is_some())
        .anchor_key("chat/composer")
        .placement(Placement::Top)
        .gutter(8.)
        .padding(0.)
        .width(248.)
        .surface_fill(k.c.layer_01)
        .non_blocking_dismiss(thread.sending())
        .exclude_anchor_press(false)
        .exclude_dismiss_keys(["chat/model-trigger", "chat/usage"])
        .focus_return(false)
        .close_on_escape(true)
        .on_close_tx(close)
        .on_key(|s: &mut Ink, e, tx| {
            if matches!(
                s.chat.picker.as_ref().map(|p| &p.page),
                Some(Page::Handoff(_))
            ) {
                return false;
            }
            match e.key {
                Key::Down => tx.focus_next_in(CONTENT, true),
                Key::Up => tx.focus_previous_in(CONTENT, true),
                _ => return false,
            }
            true
        });
    if let Some(p) = picker {
        popup = popup.child(match &p.page {
            Page::Agent => overview(s, thread),
            Page::Access => access_menu(s, thread),
            Page::Usage | Page::NearLimit => usage(s, thread, matches!(p.page, Page::NearLimit)),
            _ => picker::content(s, thread, p),
        });
    }
    let target: f32 = if status.is_some() { 110. } else { 88. };
    popup
        .build(&menu_kit(), layer)
        .w(target.min(width))
        .min_w(0.)
        .shrink()
}

pub(super) fn action(
    key: &str,
    glyph: &'static Icon,
    label: &str,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    let k = &*menu_kit();
    keyboard_button(k.interactive(row().size(26., 28.).center()))
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .child(icon(glyph, 16.).color(k.c.icon_muted))
        .on_press(press)
}

pub(super) fn header(title: &str, press: impl Fn(&mut Ink, &mut Tx) + 'static) -> El {
    row()
        .w_full()
        .h(40.)
        .items_center()
        .px(6.)
        .gap(6.)
        .child(action(
            "models/back",
            &icons::CHEVRON_LEFT,
            t("Back"),
            press,
        ))
        .child(
            text(title)
                .font(ink().title)
                .color(kit().c.text_base)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .truncate()
                .help_when_truncated(title),
        )
}

pub(super) fn back(s: &mut Ink, tx: &mut Tx) {
    open(s, Page::Agent, tx)
}

pub(super) fn item(
    key: &str,
    label: &str,
    value: &str,
    enabled: bool,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    let k = &*menu_kit();
    let off = ink().context.text_off;
    let base = if enabled { k.c.text_base } else { off };
    let muted = if enabled { k.c.text_muted } else { off };
    let line = row()
        .w_full()
        .h(28.)
        .px(10.)
        .items_center()
        .gap(8.)
        .child(
            text(label)
                .font(k.ty.ui)
                .color(base)
                .truncate()
                .help_when_truncated(label),
        )
        .child(el().grow(1.))
        .children((!value.is_empty()).then(|| {
            text(value)
                .font(k.ty.ui)
                .color(muted)
                .min_w(0.)
                .shrink()
                .truncate()
                .help_when_truncated(value)
        }))
        .child(icon(&icons::CHEVRON_RIGHT, 12.).color(muted));
    keyboard_button(k.interactive(line))
        .key(key)
        .role("button")
        .label(label)
        .description(value)
        .on_press(press)
        .disabled(!enabled)
}

pub(super) fn check(selected: bool) -> El {
    let mut slot = row().size(14., 16.).center();
    if selected {
        slot = slot.child(icon(&icons::CHECK, 14.).color(ink().on_row));
    }
    slot
}

pub(super) fn sheet(s: &Ink, header: El, body: El, height: f32) -> El {
    col()
        .w_full()
        .h(panel::menu_height(s, height).min(height))
        .min_h(0.)
        .shrink()
        .child(header)
        .child(
            kit().scroll_bar(
                body.min_h(0.)
                    .grow(1.)
                    .shrink()
                    .scroll(ScrollSpec::default()),
            ),
        )
}

fn overview(s: &Ink, thread: &Thread) -> El {
    let k = &*kit();
    let busy = thread.sending();
    let lead = thread.parent.is_none();
    let editable = lead && !busy;
    let state = &s.ext.settings.t3;
    let provider = &thread.provider;
    let title = name(s, thread);
    let head = if busy {
        header(title, close)
    } else {
        row()
            .w_full()
            .h(40.)
            .items_center()
            .pl(14.)
            .pr(6.)
            .gap(8.)
            .child(mark(s, thread))
            .child(
                text(title)
                    .font(ink().title)
                    .min_w(0.)
                    .grow(1.)
                    .shrink()
                    .truncate()
                    .help_when_truncated(title),
            )
            .child(action("models/close", &icons::CLOSE, t("Close"), close))
    };
    let model = state.model(provider);
    let selected = if provider.model.is_empty() {
        t("Default")
    } else {
        model.map_or(provider.model.as_str(), |m| &m.name)
    };
    let effort = picker::effort(model);
    let value = effort.map_or(t("Default"), |setting| {
        picker::chosen(setting, &provider.options)
    });
    let usage = timeline::usage_percent(thread);
    let percent = usage.map(|p| format!("{p}%")).unwrap_or_default();
    let mut body = col()
        .key("models/overview")
        .w_full()
        .px(4.)
        .pt(6.)
        .child(item(
            "models/open",
            t("Model"),
            selected,
            editable,
            picker::models,
        ))
        .child(item(
            "models/effort",
            t("Effort"),
            value,
            editable && effort.is_some(),
            picker::choose_effort,
        ))
        .child(item(
            "chat/access",
            t("Canvas access"),
            t(thread.scope(&s.access).label()),
            lead && s.server.is_some(),
            |s, tx| open(s, Page::Access, tx),
        ))
        .child(el().h(if busy { 0. } else { 10. }))
        .child(item(
            if usage.is_some_and(|p| p >= 90) {
                "models/usage-row"
            } else {
                "chat/usage"
            },
            t("Context and usage"),
            &percent,
            true,
            |s, tx| open(s, Page::Usage, tx),
        ));
    if !busy {
        body = body.child(el().h(6.)).child(item(
            "models/manage",
            t("Manage providers"),
            "",
            true,
            |s, tx| {
                s.chat.dismiss_menus();
                settings::open(s, Panel::Settings(Section::Agents), tx);
            },
        ));
    }
    let hint = if !lead {
        "Choose the lead chat to change settings."
    } else if busy {
        "Stop the reply to change models."
    } else if thread.turns.is_empty() {
        "Changes apply to this chat."
    } else {
        "Review context when switching models."
    };
    body = body.child(
        text(t(hint))
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .px(10.)
            .pt(if busy { 16. } else { 10. })
            .wrap(),
    );
    if provider.driver == ink_provider::Driver::T3 {
        body = body.child(
            text(t("T3 Code Scratch"))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .px(10.)
                .pt(4.),
        );
    }
    sheet(s, head, body, if busy { 214. } else { 260. })
}

fn access_menu(s: &Ink, thread: &Thread) -> El {
    let k = &*menu_kit();
    let limited = thread.limited(&s.access);
    let effective = thread.scope(&s.access);
    let mut body = col().key("models/access").w_full().px(4.).child(
        text(t(if thread.sending() && thread.pending_previews() {
            "Changing access stops the reply and discards pending previews."
        } else if thread.sending() {
            "Changing access stops the reply."
        } else if thread.pending_previews() {
            "Changing access discards pending previews."
        } else {
            "Changes apply to this chat."
        }))
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .px(10.)
        .h(30.)
        .wrap(),
    );
    for (level, detail) in [
        (Access::Edit, "Edits apply at once"),
        (Access::Propose, "You approve each edit"),
        (Access::Review, "View the canvas"),
        (Access::Off, "Keep the canvas private"),
    ] {
        let selected = level == effective;
        let disabled = limited && level >= Access::Propose;
        let (fg, detail_fg) = if disabled {
            (ink().context.text_off, ink().context.text_off)
        } else if selected {
            (ink().on_row, ink().on_row)
        } else {
            (k.c.text_base, k.c.text_muted)
        };
        let mut line = row()
            .w_full()
            .h(46.)
            .px(10.)
            .gap(8.)
            .items_center()
            .child(check(selected))
            .child(
                col()
                    .min_w(0.)
                    .grow(1.)
                    .gap(2.)
                    .child(
                        text(t(level.label()))
                            .font(k.ty.ui_medium)
                            .color(fg)
                            .truncate(),
                    )
                    .child(text(t(detail)).font(k.ty.ui).color(detail_fg).truncate()),
            );
        if selected {
            line = line.fill(ink().row);
        }
        body = body.child(
            keyboard_button(k.interactive(line))
                .key(level.label())
                .role("button")
                .label(t(level.label()))
                .description(t(detail))
                .a11y_selected(selected)
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    let Some(thread) = s.chat.threads.first() else {
                        return;
                    };
                    if s.server.is_none()
                        || thread.parent.is_some()
                        || (thread.limited(&s.access) && level >= Access::Propose)
                    {
                        return;
                    }
                    if level != thread.access {
                        if level >= Access::Propose {
                            settings::change(|p| p.chat_edits = level == Access::Edit);
                        }
                        s.chat.change_access(level);
                    }
                    close(s, tx);
                })
                .disabled(disabled),
        );
    }
    if limited {
        let session = thread.grant.is_some();
        body = body.child(el().h(4.)).child(item(
            "chat/permissions",
            t("Limited by Agents"),
            "",
            true,
            move |s, tx| {
                s.chat.dismiss_menus();
                if session {
                    crate::chrome::open_agents(s);
                } else {
                    extensions::open_extensions(s);
                    tx.focus_when_shown("permissions/access", tx.by_keys());
                }
            },
        ));
    }
    sheet(
        s,
        header(t("Canvas access"), back),
        body,
        if limited { 294. } else { 264. },
    )
}

fn usage(s: &Ink, thread: &Thread, direct: bool) -> El {
    let details = timeline::usage_details(thread).unwrap_or_else(|| {
        text(t("No usage reported yet."))
            .font(kit().ty.ui)
            .color(kit().c.text_muted)
            .wrap()
    });
    let body = col()
        .key("models/usage")
        .w_full()
        .px(14.)
        .pt(6.)
        .child(details);
    let height = if timeline::usage_percent(thread).is_some_and(|p| p >= 90) {
        202.
    } else {
        182.
    };
    sheet(
        s,
        header(t("Context and usage"), move |s, tx| {
            if direct { close(s, tx) } else { back(s, tx) }
        }),
        body,
        height,
    )
}
