use super::{
    Access, COMPOSER, Thread, panel,
    picker::{self, Page, Picker},
    timeline,
};
use crate::wet::Pours;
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

mod roster;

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
        .size(20., if ink().wet.is_some() { 20. } else { 8. })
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
    let wet = ink().wet.is_some();
    let mut trigger = row()
        .w_full()
        .h(if wet { 32. } else { 28. })
        .px(if wet && width >= 70. {
            8.
        } else if compact {
            0.
        } else {
            4.
        })
        .gap(if wet {
            6.
        } else if compact {
            2.
        } else {
            4.
        })
        .items_center()
        .children(status.filter(|_| !wet).map(|glyph| {
            icon(glyph, 14.)
                .color(k.c.icon_base)
                .help(t(access.label()))
                .help_anchor("chat/composer")
                .help_above()
        }))
        .children((!wet).then(|| mark(s, thread)))
        .child(
            text(name(s, thread))
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(icon(&icons::CHEVRON_DOWN, if wet { 10. } else { 12. }).color(k.c.icon_muted));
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
                open(
                    s,
                    if ink().wet.is_some() {
                        Page::Roster
                    } else {
                        Page::Agent
                    },
                    tx,
                )
            }
        });
    let mut popup = Popover::new("chat/model")
        .content_key(CONTENT)
        .label(t("Agent settings"))
        .trigger(trigger)
        .open(picker.is_some())
        .anchor_key("chat/composer")
        .placement(Placement::Top)
        .gutter(if wet { 10. } else { 8. })
        .padding(0.)
        .width(
            if wet && picker.is_some_and(|p| matches!(p.page, Page::Roster)) {
                240.
            } else if wet && picker.is_some_and(|p| matches!(p.page, Page::Access)) {
                panel::menu_width(s, 420.)
            } else {
                248.
            },
        )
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
            Page::Roster if wet => roster::view(s, thread),
            Page::Roster => overview(s, thread),
            Page::Agent => overview(s, thread),
            Page::Access => access_menu(s, thread),
            Page::Usage | Page::NearLimit => usage(s, thread, matches!(p.page, Page::NearLimit)),
            _ => picker::content(s, thread, p),
        });
    }
    let target: f32 = if wet {
        32. + 7. * name(s, thread).chars().count() as f32
    } else if status.is_some() {
        110.
    } else {
        88.
    };
    popup
        .pour_up(&menu_kit(), layer)
        .w(target.min(width.max(0.)))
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
    let head = if ink().wet.is_some() {
        header(title, |s, tx| open(s, Page::Roster, tx))
    } else if busy {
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
        .child(usage_row(thread));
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
    if ink().wet.is_some() {
        body = body
            .child(item("chat/skill", t("Use a skill"), "/", true, |s, tx| {
                super::mentions::begin(s, tx, true)
            }))
            .child(item(
                "chat/comments",
                t("Canvas comments…"),
                "",
                true,
                super::comments::open,
            ))
            .child(item(
                "chat/plan",
                t(if thread.planning {
                    "Exit plan"
                } else {
                    "Plan with a team"
                }),
                "",
                editable,
                panel::plan,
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
    let extra = if ink().wet.is_some() { 84. } else { 0. };
    sheet(s, head, body, extra + if busy { 214. } else { 260. })
}

fn apply_access(s: &mut Ink, tx: &mut Tx, id: u64, level: Access) {
    let roster = s
        .chat
        .picker
        .as_ref()
        .is_some_and(|p| matches!(p.page, Page::Roster));
    if !s
        .chat
        .picker
        .as_ref()
        .is_some_and(|p| p.thread == id && matches!(p.page, Page::Access | Page::Roster))
    {
        return;
    }
    let Some(thread) = s.chat.threads.first().filter(|thread| thread.id == id) else {
        return;
    };
    if s.server.is_none()
        || thread.parent.is_some()
        || (thread.limited(&s.access) && level >= Access::Propose)
    {
        return;
    }
    if roster && (thread.sending() || thread.pending_previews()) {
        return open(s, Page::Access, tx);
    }
    if level != thread.access {
        if level >= Access::Propose {
            settings::change(|p| p.chat_edits = level == Access::Edit);
        }
        s.chat.change_access(level);
    }
    if !roster {
        close(s, tx);
    }
}

fn access_choices(s: &Ink, thread: &Thread, effective: Access) -> El {
    const LEVELS: [Access; 3] = [Access::Review, Access::Propose, Access::Edit];
    let k = &*menu_kit();
    let id = thread.id;
    let width = ((panel::menu_width(s, 420.) - 32.) / 3.).floor();
    let pair = thread
        .actor(s)
        .pair
        .unwrap_or_else(|| ink().wet.unwrap().agent(&thread.provider.name));
    let preview = s
        .chat
        .picker
        .as_ref()
        .and_then(|p| p.access_preview)
        .unwrap_or(effective);
    let limited = thread.limited(&s.access);
    let mut group = row().w_full().gap(6.).justify_center();
    for (index, level) in LEVELS.into_iter().enumerate() {
        let disabled = limited && level >= Access::Propose;
        let selected = effective == level;
        let hint = t(match level {
            Access::Review => "View the canvas",
            Access::Propose => "You approve each edit",
            Access::Edit => "Edits apply at once",
            Access::Off => unreachable!(),
        });
        let label = t(level.label());
        let cell = keyboard_button(k.interactive(col().w(width).shrink_by(0.)))
            .role("radio")
            .key(level.label())
            .checked(selected)
            .label(label)
            .help(hint)
            .description(hint)
            .child(super::access_tank(
                format!("chat/access/{id}/{index}"),
                pair,
                index + 1,
                preview as usize,
                [width, 78.],
            ))
            .child(
                row()
                    .w_full()
                    .h(28.)
                    .center()
                    .gap(3.)
                    .fill(if selected { ink().row } else { k.c.layer_01 })
                    .children(selected.then(|| check(true)))
                    .child(
                        text(label)
                            .font(k.ty.ui_medium)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                            .help_when_truncated(label),
                    ),
            )
            .on_press(move |s: &mut Ink, tx: &mut Tx| apply_access(s, tx, id, level))
            .on_drag(move |s: &mut Ink, d: &mut rune::Drag, tx| {
                let Some(p) = s
                    .chat
                    .picker
                    .as_mut()
                    .filter(|p| p.thread == id && matches!(p.page, Page::Access))
                else {
                    return;
                };
                let x = d.x + index as f32 * (width + 6.);
                let position = (x / (width + 6.)).floor();
                let target = LEVELS.get(position as usize).copied().filter(|level| {
                    !d.cancelled()
                        && x >= 0.
                        && x % (width + 6.) <= width
                        && (0. ..=d.h).contains(&d.y)
                        && (!limited || *level == Access::Review)
                });
                if d.phase == rune::Phase::Up {
                    p.access_preview = None;
                    if let Some(level) = target {
                        apply_access(s, tx, id, level);
                    }
                } else {
                    p.access_preview = target;
                }
            })
            .disabled(disabled);
        group = group.child(cell);
    }
    let private = effective == Access::Off;
    col().w_full().gap(8.).child(group).child(
        keyboard_button(k.interactive(row().h(32.).w_full().items_center().px(10.).gap(6.)))
            .key(Access::Off.label())
            .role("radio")
            .checked(private)
            .label(t(Access::Off.label()))
            .description(t("Keep the canvas private"))
            .child(check(private))
            .child(text(t(Access::Off.label())).font(k.ty.ui_medium))
            .child(
                text(t("Keep the canvas private"))
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .on_press(move |s: &mut Ink, tx: &mut Tx| apply_access(s, tx, id, Access::Off)),
    )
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
        .h(if ink().wet.is_some() { 40. } else { 30. })
        .wrap(),
    );
    let id = thread.id;
    if ink().wet.is_some() {
        body = body.child(access_choices(s, thread, effective).mt(8.));
    } else {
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
                    .on_press(move |s: &mut Ink, tx: &mut Tx| apply_access(s, tx, id, level))
                    .disabled(disabled),
            );
        }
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

fn usage_row(thread: &Thread) -> El {
    let k = &*menu_kit();
    let show = |s: &mut Ink, tx: &mut Tx| open(s, Page::Usage, tx);
    let (label, value, percent, near_limit) = match timeline::usage::measured(thread) {
        None => (t("Context"), t("No usage yet").to_owned(), None, false),
        Some(u) => {
            if let Some(p) = timeline::usage::percent_used(u) {
                (
                    t("Context"),
                    tf("{0}% used", &[&p.to_string()]),
                    Some(p),
                    p >= 90,
                )
            } else if let Some(used) = u.quota_used_percent {
                let left = 100u8.saturating_sub(used);
                (
                    t("Quota"),
                    tf("{0}% left", &[&left.to_string()]),
                    Some(left.into()),
                    false,
                )
            } else {
                let (label, value) = timeline::usage::token_summary(u);
                return item("chat/usage", label, &value, true, show);
            }
        }
    };
    let reported = percent.is_some();
    let mut ruler = row().items_center().gap(2.);
    for tick in 1..=20 {
        let height = if !reported {
            2.
        } else if tick % 5 == 0 {
            12.
        } else {
            8.
        };
        let filled = percent.is_some_and(|p| tick * 5 <= p);
        ruler = ruler.child(el().size(2., height).fill(if filled {
            k.c.text_accent
        } else {
            k.c.border_strong
        }));
    }
    let line = row()
        .w_full()
        .h(28.)
        .px(10.)
        .items_center()
        .child(
            text(label)
                .font(k.ty.ui)
                .w(58.)
                .truncate()
                .help_when_truncated(label)
                .color(if reported {
                    k.c.text_base
                } else {
                    k.c.text_muted
                }),
        )
        .child(ruler);
    if !reported {
        return line.key("chat/usage").fill(k.c.layer_01).child(
            text(value)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .ml(10.)
                .shrink()
                .truncate(),
        );
    }
    let line = line
        .child(el().grow(1.))
        .child(text(&value).font(k.ty.mono).color(if near_limit {
            k.c.warning.fg
        } else {
            k.c.text_muted
        }))
        .child(
            icon(&icons::CHEVRON_RIGHT, 12.)
                .color(k.c.text_muted)
                .ml(8.),
        );
    keyboard_button(k.interactive(line))
        .key(if near_limit {
            "models/usage-row"
        } else {
            "chat/usage"
        })
        .role("button")
        .label(t("Context and usage"))
        .description(format!("{label}, {value}"))
        .on_press(show)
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
