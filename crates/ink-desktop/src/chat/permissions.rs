use super::{Access, Chat, Thread, access_tank, agent_drop, agent_menu, home, signal};
use crate::{
    canvas, chrome,
    icons::{self, icon},
    settings::{self, Panel, t, tf},
    state::Ink,
    theme::{ink, kit},
    widgets::{Button, keyboard_button},
};
use ink_agent::{ChatAccess, Level};
use ink_provider::Provider;
use rune::{Color, El, Tx, col, row, text};
use rune_kit::ButtonVariant;

const LEVELS: [Access; 3] = [Access::Review, Access::Propose, Access::Edit];
pub(super) const PAUSED: &str =
    "Agents are paused for this design. Choose Let them work in Settings → Agents.";

fn current(s: &Ink, tab: u64) -> bool {
    !s.at_home && s.tab_id == tab && matches!(settings::showing(s), Some(Panel::Settings(_)))
}

fn listed(chat: &Chat, thread: &Thread) -> bool {
    thread.parent.is_none() && (chat.open_tabs.ids().contains(&thread.id) || thread.sending())
}

fn change(s: &mut Ink, tab: u64, id: u64, access: Access) {
    s.chat.permission_preview = None;
    if !current(s, tab) || s.server.is_none() || s.access.paused(&s.owner) {
        return;
    }
    let Some(thread) = s.chat.find(id) else {
        return;
    };
    if !listed(&s.chat, thread)
        || thread.access == access
        || (access >= Access::Propose && thread.limited(&s.access))
    {
        return;
    }
    s.chat.change_thread_access(id, access);
}

fn detail(level: Access) -> &'static str {
    t(match level {
        Access::Off => "Only talks with you",
        Access::Review => "Looks and leaves notes",
        Access::Propose => "Shows you first, then changes",
        Access::Edit => "Changes things by itself",
    })
}

fn identity(name: &str, pair: [Color; 2], status: &str, info: &str, action: Option<El>) -> El {
    let k = &*kit();
    let line = |value: &str| {
        text(value)
            .font(k.ty.ui)
            .h(17.)
            .color(k.c.text_muted)
            .truncate()
            .help_when_truncated(value.to_owned())
    };
    row()
        .grow(1.)
        .min_w(0.)
        .gap(8.)
        .child(agent_drop(pair, 40.).ml(-4.).mt(2.))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .pt(7.)
                .child(
                    text(name)
                        .font(ink().panel_title)
                        .h(17.)
                        .mb(4.)
                        .truncate()
                        .help_when_truncated(name.to_owned()),
                )
                .child(line(status))
                .child(line(info))
                .children(action),
        )
}

struct Agent<'a> {
    key: String,
    name: &'a str,
    pair: [Color; 2],
    level: Access,
    status: &'a str,
    thread: Option<&'a Thread>,
}

fn manage(s: &mut Ink) {
    settings::close(s);
    chrome::open_agents(s);
}

impl Agent<'_> {
    fn view(self, s: &Ink, width: f32, first: bool) -> El {
        let k = &*kit();
        let tab = s.tab_id;
        let size = if width > 900. {
            [214., 132.]
        } else {
            [((width - 12.) / 3.).clamp(48., 130.), 84.]
        };
        let [w, h] = size;
        let narrow = width < 600.;
        let paused = s.access.paused(&s.owner);
        let id = self.thread.map(|thread| thread.id);
        let limited = self.thread.is_some_and(|thread| thread.limited(&s.access));
        let preview = s
            .chat
            .permission_preview
            .filter(|(target, _)| Some(*target) == id)
            .map_or(self.level, |(_, access)| access);
        let action = id.map(|id| {
            let talk = self.level == Access::Off;
            let target = if talk { Access::Review } else { Access::Off };
            Button::new(t("Only talk"))
                .variant(if talk {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Neutral
                })
                .on_press(move |s: &mut Ink| change(s, tab, id, target))
                .build(k)
                .key(format!("{}/talk", self.key))
                .label(tf("Only talk, {0}", &[self.name]))
                .checked(talk)
                .description(detail(target))
                .disabled(paused || s.server.is_none())
                .size(94., 28.)
                .mt(8.)
        });
        let mut info = identity(
            self.name,
            self.pair,
            if paused {
                t("Stopped by you")
            } else {
                self.status
            },
            if paused { "" } else { detail(self.level) },
            action,
        );
        if let Some(thread) = self.thread {
            let warning = if thread.sending() && thread.pending_previews() {
                Some("Changing access stops the reply and discards pending previews.")
            } else if thread.sending() {
                Some("Changing access stops the reply.")
            } else if thread.pending_previews() {
                Some("Changing access discards pending previews.")
            } else if limited {
                Some("This chat can only inspect the canvas.")
            } else {
                None
            };
            if let Some(warning) = warning {
                info = col().min_w(0.).grow(1.).child(info).child(
                    text(t(warning))
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .ml(44.)
                        .mt(6.)
                        .wrap(),
                );
            }
        }
        let mut cells = row().gap(6.).shrink_by(0.);
        for (i, level) in LEVELS.into_iter().enumerate() {
            let title = t(["Look", "Ask first", "Edit"][i]);
            let selected = !paused && self.level == level;
            let key = format!("{}/{}", self.key, i + 1);
            let label = tf("{0}, {1}", &[self.name, title]);
            let hint = if id.is_none() {
                t("Manage agent access")
            } else {
                detail(level)
            };
            let mut cell = keyboard_button(k.interactive(col().w(w).shrink_by(0.)))
                .key(key.clone())
                .label(label)
                .description(hint)
                .help(hint)
                .child(access_tank(
                    key,
                    self.pair,
                    i + 1,
                    if paused { 0 } else { preview as usize },
                    size,
                ))
                .child(
                    row()
                        .w_full()
                        .h(28.)
                        .gap(4.)
                        .center()
                        .fill(if selected { ink().row } else { ink().canvas })
                        .children(selected.then(|| icon(&icons::CHECK, 12.).color(k.c.text_base)))
                        .child(
                            text(title)
                                .font(k.ty.ui)
                                .min_w(0.)
                                .shrink()
                                .truncate()
                                .help_when_truncated(title)
                                .color(if selected {
                                    k.c.text_base
                                } else {
                                    k.c.text_muted
                                }),
                        ),
                );
            cell = if let Some(id) = id {
                cell.role("radio")
                    .checked(selected)
                    .disabled(paused || s.server.is_none() || (limited && level >= Access::Propose))
                    .on_press(move |s: &mut Ink| change(s, tab, id, level))
                    .on_drag(move |s: &mut Ink, drag: &mut rune::Drag, _| {
                        let x = drag.x + (w + 6.) * i as f32;
                        let target = LEVELS.get((x / (w + 6.)) as usize).copied().filter(|next| {
                            !drag.cancelled()
                                && (0. ..=h + 28.).contains(&drag.y)
                                && x >= 0.
                                && x % (w + 6.) <= w
                                && (!limited || *next == Access::Review)
                        });
                        if drag.phase == rune::Phase::Up {
                            s.chat.permission_preview = None;
                            if let Some(next) = target {
                                change(s, tab, id, next);
                            }
                        } else {
                            s.chat.permission_preview = target.map(|next| (id, next));
                        }
                    })
            } else {
                cell.role("button").on_press(manage).disabled(paused)
            };
            cells = cells.child(cell);
        }
        let layout = if narrow {
            col().gap(10.)
        } else {
            row().gap(18.)
        };
        layout
            .w_full()
            .key(self.key)
            .pt(if first { 8. } else { 14. })
            .pb(14.)
            .border_sides([0., 0., 1., 0.], k.c.border_base)
            .child(info)
            .child(cells)
    }
}

fn connect(tab: u64, provider: &Provider, pair: [Color; 2], paused: bool) -> El {
    let k = &*kit();
    let p = provider.clone();
    let id = &provider.id;
    let label = tf("Connect {0}", &[&provider.name]);
    row()
        .w_full()
        .min_h(91.)
        .py(14.)
        .gap(8.)
        .key(format!("settings/available/{id}"))
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(identity(
            &provider.name,
            pair,
            t("Found on this computer"),
            t("Not in this design yet"),
            None,
        ))
        .child(
            Button::new(t("Connect"))
                .variant(ButtonVariant::Contrast)
                .on_press(move |s: &mut Ink| {
                    if !current(s, tab)
                        || !home::available(s, &p)
                        || s.server.is_none()
                        || s.access.paused(&s.owner)
                        || s.chat
                            .threads
                            .iter()
                            .any(|thread| listed(&s.chat, thread) && thread.provider.id == p.id)
                    {
                        return;
                    }
                    let mut thread = Thread::new(p.clone());
                    thread.access = Access::Review;
                    s.chat.insert_tab(thread);
                    s.chat.dismiss_menus();
                })
                .build(k)
                .key(format!("settings/connect/{id}"))
                .disabled(paused)
                .label(label)
                .help(t("Start a new chat with review access"))
                .size(78., 32.)
                .mt(12.),
        )
}

pub(crate) fn participants(s: &Ink, width: f32) -> Vec<El> {
    let mut rows = vec![];
    let Some(wet) = ink().wet.filter(|_| !s.at_home) else {
        return rows;
    };
    let threads = || {
        s.chat
            .threads
            .iter()
            .filter(|thread| listed(&s.chat, thread))
    };
    for thread in threads() {
        let name = agent_menu::name(s, thread);
        let duplicate =
            threads().any(|other| other.id != thread.id && agent_menu::name(s, other) == name);
        let numbered = duplicate.then(|| format!("{name} {}", thread.number));
        let agent = Agent {
            key: format!("settings/chat/{}", thread.id),
            name: numbered.as_deref().unwrap_or(name),
            pair: thread
                .actor(s)
                .pair
                .unwrap_or_else(|| wet.agent(&thread.provider.name)),
            level: thread.scope(&s.access),
            status: signal::status(thread).unwrap_or_else(|| t("Waiting for you")),
            thread: Some(thread),
        };
        rows.push(agent.view(s, width, rows.is_empty()));
    }
    for person in canvas::others(s) {
        let session = &person.session;
        if threads().any(|thread| {
            thread
                .grant
                .as_ref()
                .is_some_and(|grant| grant.session() == session)
        }) {
            continue;
        }
        let chat = s.chat.session_access(session);
        let temporary = s
            .access
            .grant(session, &s.owner)
            .is_some_and(|g| g.active && g.variation.is_none());
        let edits = s.access.standing_level(session, &s.owner) == Level::Edit || temporary;
        let level = match chat {
            Some(ChatAccess::Plan | ChatAccess::ReviewOnly) => Access::Review,
            _ if !edits => Access::Review,
            Some(ChatAccess::AskToEdit) => Access::Propose,
            _ => Access::Edit,
        };
        let agent = Agent {
            key: format!("settings/person/{session}"),
            name: &person.name,
            pair: s.colors.pair(session),
            level,
            status: t(if temporary {
                "Temporary edit access"
            } else {
                "In this design"
            }),
            thread: None,
        };
        rows.push(agent.view(s, width, rows.is_empty()));
    }
    if s.server.is_some() {
        for provider in s.ext.settings.t3.installed(&settings::prefs().providers) {
            if !threads().any(|thread| thread.provider.id == provider.id) {
                rows.push(connect(
                    s.tab_id,
                    provider,
                    wet.agent(&provider.name),
                    s.access.paused(&s.owner),
                ));
            }
        }
    }
    rows.push(pause_control(s).mb(28.));
    rows
}

pub(crate) fn pause_control(s: &Ink) -> El {
    let k = &*kit();
    let tab = s.tab_id;
    let paused = s.access.paused(&s.owner);
    let label = t(if paused {
        "Let them work"
    } else {
        "Stop everyone"
    });
    let hint = t(if paused {
        "Agents can’t access this design. Resuming won’t restart replies or restore temporary access."
    } else {
        "Pauses access to this design, stops replies and ends temporary access. Existing edits stay."
    });
    row()
        .w_full()
        .items_center()
        .gap(14.)
        .pt(16.)
        .child(
            Button::new(label)
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Ink, _: &mut Tx| {
                    if !current(s, tab) || s.access.paused(&s.owner) != paused {
                        return;
                    }
                    s.access.set_paused(&s.owner, !paused);
                    s.chat.permission_preview = None;
                    if paused {
                        for thread in &mut s.chat.threads {
                            if thread.error.as_deref() == Some(t(PAUSED)) {
                                thread.error = None;
                            }
                        }
                    } else {
                        for thread in &mut s.chat.threads {
                            // A stopped reply drops its grant. Preserve any stricter scope it had.
                            if thread.sending() && thread.grant.is_some() {
                                thread.access = thread.scope(&s.access);
                            }
                            thread.expire_previews();
                        }
                        s.chat.stop_replies();
                    }
                })
                .build(k)
                .key("settings/agents/stop")
                .description(hint)
                .size(111., 32.),
        )
        .child(
            text(hint)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .min_w(0.)
                .shrink()
                .wrap(),
        )
}
