use super::*;
use crate::wet::Pours;
use ink_agent::{ChatAccess, GrantDuration, GrantInfo, Level};
use rune::ScrollSpec;
use rune_kit::Popover;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const DURATIONS: [(&str, &str, GrantDuration); 4] = [
    ("15m", "15 minutes", GrantDuration::Minutes15),
    ("1h", "1 hour", GrantDuration::Hour),
    ("4h", "4 hours", GrantDuration::Hours4),
    ("disconnect", "Until disconnect", GrantDuration::Disconnect),
];

/// Keep the countdown and Chat's access label current even after the dialog closes.
#[derive(Default)]
pub(crate) struct GrantClock {
    deadlines: HashMap<String, Instant>,
    next: Option<Instant>,
}

impl GrantClock {
    fn track(&mut self, session: &str, remaining: Duration) {
        let now = Instant::now();
        self.deadlines.insert(session.to_owned(), now + remaining);
        self.next = Some(now);
    }

    pub(crate) fn poll(&mut self, access: &ink_agent::Access) -> bool {
        let Some(next) = self.next else { return false };
        let now = Instant::now();
        if next > now {
            return false;
        }
        self.deadlines
            .retain(|session, end| *end > now && access.has_grant(session));
        self.next = self
            .deadlines
            .values()
            .map(|end| {
                let minutes = minutes_left(*end - now);
                *end - Duration::from_secs((minutes - 1) * 60)
            })
            .min();
        true
    }
}

fn minutes_left(left: Duration) -> u64 {
    left.as_millis().div_ceil(60_000).max(1) as u64
}

fn assigned<'a>(s: &'a Ink, session: &'a str) -> impl Iterator<Item = (&'a str, &'a str, &'a str)> {
    s.full().comments.iter().filter_map(move |c| {
        let variation = c.variation.as_ref()?;
        if c.request_to.as_deref() != Some(session) || !c.pending_request() {
            return None;
        }
        let node = c.node_id.as_ref()?;
        let frame = s.full().nodes.get(node)?;
        s.full().roots.contains(node).then_some((
            c.id.as_str(),
            variation.direction.as_str(),
            frame.name.as_str(),
        ))
    })
}

pub(crate) fn open_agents(s: &mut Ink) {
    settings::connect::scan(s);
    s.ext.settings.access_menu = None;
    s.ext.settings.renaming_agent = None;
    s.open = Some(Open::Activity);
}

fn close(s: &mut Ink) {
    s.ext.settings.access_menu = None;
    s.ext.settings.renaming_agent = None;
    s.open = None;
}

pub(super) fn following(s: &Ink) -> Option<El> {
    let session = s.following.as_deref()?;
    let [left, _, right, _] = s.insets();
    let width = (s.view.size[0] - left - right).clamp(160., 244.);
    let x = left + (s.view.size[0] - left - right - width) / 2.;
    let label = tf("Following {0}", &[name(s, session)]);
    Some(
        surface(
            row()
                .key("following")
                .size(width, 36.)
                .items_center()
                .pl(12.)
                .pr(8.)
                .gap(8.)
                .child(crate::theme::stripe(s.colors.pair(session)).size(40., 8.))
                .child(
                    text(&label)
                        .font(kit().ty.ui_medium)
                        .min_w(0.)
                        .grow(1.)
                        .truncate()
                        .help_when_truncated(label.clone()),
                )
                .child(
                    Button::new(t("Stop"))
                        .variant(ButtonVariant::Neutral)
                        .on_press(|s: &mut Ink| s.following = None)
                        .build(&kit())
                        .key("following/stop")
                        .size(64., 26.),
                ),
        )
        .absolute(x, 64.),
    )
}

pub(super) fn activity_list(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let mut popups = vec![];
    let title = tf("Agents in {0}", &[tabs::title(s, s.tab_id)]);
    let empty = canvas::others(s).next().is_none();
    let available = served(s);
    let mut list = col()
        .key("connected-agents")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .scroll_margin(4.);
    let mut clients = Vec::new();
    for other in canvas::others(s) {
        let session = &other.session;
        let page = s
            .full()
            .pages
            .iter()
            .find(|p| p.id == other.page_id && p.id != s.page_id);
        let on = match other.selection.as_slice() {
            _ if page.is_some() => tf("On page {0}", &[page.map_or("", |p| p.name.as_str())]),
            [] => t("Nothing selected").to_owned(),
            [id] => s
                .shown()
                .node(id)
                .map_or_else(|| t("Editing").to_owned(), |n| tf("On {0}", &[&n.name])),
            ids => tn(ids.len(), "On {0} layer", "On {0} layers"),
        };
        let client = s
            .server
            .as_ref()
            .and_then(|server| server.client_name(session));
        let detail = match &client {
            Some(client) if settings::prefs().show_client && client != &other.name => {
                format!("{client}, {on}")
            }
            _ => on,
        };
        clients.extend(client);
        list = list.child(person(s, session, &other.name, detail, &mut popups));
    }
    let mut found = false;
    if available {
        for (client, state) in settings::connect::found(s) {
            if clients
                .iter()
                .any(|name| name.eq_ignore_ascii_case(client.name()))
            {
                continue;
            }
            list = list.child(client_row(client, state));
            found = true;
        }
    }
    let compact = !available || (empty && !found);
    if compact {
        let (heading, hint) = if available {
            (
                "No agents connected",
                "Connect a coding tool, then start a new session in it.",
            )
        } else {
            (
                "Agents can’t reach this design",
                "Check the pipe name and reopen the design.",
            )
        };
        list = list
            .child(text(t(heading)).font(ink().title).mt(12.))
            .child(detail(t(hint)).mt(8.))
            .children((!available).then(|| pipe_name(s)));
    }
    let hint = if empty {
        "Connect a coding tool or start a chat in Ink."
    } else {
        "Review lets agents read and comment. Edit also lets them change and save this design."
    };
    let heading = row()
        .w_full()
        .items_center()
        .child(
            text(&title)
                .role("heading")
                .font(ink().title)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .help_when_truncated(title.clone()),
        )
        .child(mini(
            "activity/close".into(),
            &icons::CLOSE,
            "Close",
            |s, _| close(s),
        ));
    let footer = row()
        .w_full()
        .h(66.)
        .shrink_by(0.)
        .items_center()
        .gap(8.)
        .child(
            Button::new(t("Connect another agent"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Ink, tx: &mut Tx| settings::open(s, Panel::Connect, tx))
                .build(k)
                .key("activity/connect"),
        )
        .child(
            Button::new(t("Defaults and files"))
                .variant(ButtonVariant::Ghost)
                .on_press(extensions::open_extensions)
                .build(k)
                .key("activity/permissions"),
        )
        .child(el().grow(1.))
        .children((ink().wet.is_some() && s.chat.replying()).then(|| {
            Button::new(t("Stop all replies"))
                .variant(ButtonVariant::Neutral)
                .on_press(|s: &mut Ink| s.chat.stop_replies())
                .build(k)
                .key("activity/stop-replies")
                .help(t("Stop chats and team tasks in this design"))
        }))
        .child(
            Button::new(t("Done"))
                .variant(ButtonVariant::Contrast)
                .on_press(close)
                .build(k)
                .key("activity/done")
                .size(64., 26.),
        );
    let body = col()
        .w_full()
        .h_full()
        .px(24.)
        .child(
            col()
                .h(84.)
                .pt(14.)
                .shrink_by(0.)
                .child(heading)
                .child(detail(t(hint)).mt(2.)),
        )
        .child(k.scroll_bar(list))
        .child(footer);
    Dialog::new("activity", title)
        .open(true)
        .header(false)
        .body_padded(false)
        .width(648.)
        .height(if compact { 238. } else { 424. })
        .layer_margin(16.)
        .focus_return(if s.place().actions.w == place::TOOL {
            "more-actions"
        } else {
            "activity-button"
        })
        .child(body)
        .on_close(close)
        .build(k, layer);
    layer.extend(popups);
}

fn detail(words: &str) -> El {
    text(words)
        .font(kit().ty.ui)
        .color(kit().c.text_muted)
        .truncate()
        .help_when_truncated(words.to_owned())
}

fn client_row(client: ink_connect::Client, state: &ink_connect::State) -> El {
    use ink_connect::State;
    let (info, action) = match state {
        State::Connected => ("Set up. Open a new session to join.", "Manage"),
        State::Edited => ("Changed outside Ink", "Review"),
        State::Outdated => ("Connection needs an update", "Update…"),
        State::Unreadable(_) => ("Ink can’t read the settings file.", "View file"),
        _ => ("Found on this computer, not connected", "Connect"),
    };
    let k = &*kit();
    row()
        .w_full()
        .h(56.)
        .shrink_by(0.)
        .items_center()
        .gap(12.)
        .child(
            row()
                .w(40.)
                .child(crate::theme::unassigned())
                .child(crate::theme::unassigned()),
        )
        .child(
            col()
                .grow(1.)
                .gap(2.)
                .child(text(client.name()).font(k.ty.ui_medium))
                .child(detail(t(info))),
        )
        .child(
            Button::new(t(action))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    settings::connect::open_client(s, client, tx)
                })
                .build(k)
                .key(format!("activity/configure/{}", client.name()))
                .size(104., 26.),
        )
}

fn person(s: &Ink, session: &str, who: &str, location: String, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let following = s.following.as_deref() == Some(session);
    let target = session.to_owned();
    let follow = Button::new(t(if following { "Stop" } else { "Follow" }))
        .variant(ButtonVariant::Neutral)
        .on_press(move |s: &mut Ink| {
            if s.following.as_ref() == Some(&target) {
                s.following = None;
            } else if canvas::others(s).any(|p| p.session == target) {
                s.following = Some(target.clone());
                close(s);
            }
        })
        .build(k)
        .key(format!("follow/{session}"))
        .size(66., 26.)
        .help(tf(
            if following {
                "Stop following {0}"
            } else {
                "Move your view to {0}’s selection"
            },
            &[who],
        ));
    let grant = s.access.grant(session, &s.owner);
    let chat = s.chat.session_access(session);
    let fixed = matches!(chat, Some(ChatAccess::Plan | ChatAccess::ReviewOnly));
    let ask = chat == Some(ChatAccess::AskToEdit);
    let mut actions = row()
        .w_full()
        .h(30.)
        .items_center()
        .gap(4.)
        .child(agent_label(s, session, who))
        .child(follow);
    let mut choices = row().w(216.).gap(8.).shrink_by(0.);
    if fixed {
        choices = choices
            .center()
            .child(text(t("Review only")).font(k.ty.ui_medium));
    } else {
        actions = actions.child(picker(s, session, ask, layer));
        let editing = s.access.standing_level(session, &s.owner) == Level::Edit
            || grant
                .as_ref()
                .is_some_and(|g| g.active && g.variation.is_none());
        choices = choices
            .child(choice(s, session, Level::Review, false, !editing))
            .child(choice(s, session, Level::Edit, ask, editing));
    }
    let mut caption = row().items_center().gap(4.).w_full();
    let message = if fixed {
        t("This chat can only inspect the canvas.").into()
    } else if let Some(message) = status(s, session, grant.as_ref()) {
        let target = session.to_owned();
        caption = caption.child(
            Button::new(t("Revoke"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    if s.access.has_grant(&target) {
                        s.access.revoke(&target);
                        tx.focus(format!("agent-access/{target}-trigger"), false);
                    }
                })
                .build(k)
                .key(format!("revoke/{session}"))
                .size(66., 26.)
                .label(tf("Revoke temporary access for {0}", &[who])),
        );
        message
    } else if s.access.standing_level(session, &s.owner) == Level::Review {
        if s.access.level_override(session) == Some(Level::Review) {
            t("Access ended. Review only.").into()
        } else {
            t("Review only").into()
        }
    } else if ask {
        t("You approve each edit.").into()
    } else if s.access.override_for(session, &s.owner).is_some() {
        t("Can edit this design").into()
    } else {
        t("Window default when this agent joined").into()
    };
    row()
        .key(format!("person/{session}"))
        .w_full()
        .h(110.)
        .shrink_by(0.)
        .gap(12.)
        .child(if ink().wet.is_some() {
            crate::chat::agent_drop(s.colors.pair(session), 40.)
        } else {
            crate::theme::stripe(s.colors.pair(session))
                .size(40., 8.)
                .mt(13.)
        })
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .child(actions)
                .child(detail(&location))
                .child(caption.child(detail(&message).min_w(0.).grow(1.)).mt(4.)),
        )
        .child(choices.h(86.))
}

fn choice(s: &Ink, session: &str, level: Level, ask: bool, selected: bool) -> El {
    let k = &*kit();
    let label = t(if ask {
        "Ask to edit"
    } else if level == Level::Edit {
        "Edit"
    } else {
        "Review"
    });
    let thumbnail = if ink().wet.is_some() {
        let step = if level == Level::Review {
            1
        } else if ask {
            2
        } else {
            3
        };
        crate::chat::access_tank(
            format!("agent/tank/{session}/{level:?}"),
            s.colors.pair(session),
            step,
            if selected || level == Level::Review {
                step
            } else {
                1
            },
            [104., 60.],
        )
    } else {
        brand::access_thumbnail(s.colors.pair(session), level, selected)
    };
    let target = session.to_owned();
    let tab = s.tab_id;
    crate::widgets::keyboard_button(k.interactive(col().size(104., 86.).items_center().gap(6.)))
        .key(format!("agent/{session}/{level:?}"))
        .role("radio")
        .checked(selected)
        .label(tf("{0}, {1}", &[name(s, session), label]))
        .disabled(s.access.paused(&s.owner))
        .on_press(move |s: &mut Ink| {
            if current(s, tab, &target) && !s.access.paused(&s.owner) {
                s.access.set_for(&target, &s.owner, Some(level));
            }
        })
        .child(thumbnail)
        .child(if selected && ink().wet.is_some() {
            row()
                .w_full()
                .h(20.)
                .center()
                .gap(4.)
                .fill(ink().row)
                .child(crate::icons::icon(&icons::CHECK, 12.))
                .child(text(label).font(k.ty.ui_medium).color(ink().on_row))
        } else {
            text(label).font(k.ty.ui).color(k.c.text_weak)
        })
}

fn current(s: &Ink, tab: u64, session: &str) -> bool {
    s.tab_id == tab
        && s.open == Some(Open::Activity)
        && s.server
            .as_ref()
            .is_some_and(|server| server.client_name(session).is_some())
}

fn picker(s: &Ink, session: &str, ask: bool, layer: &mut Vec<El>) -> El {
    const CONTENT: &str = "activity/grants";
    let k = &*kit();
    let target = session.to_owned();
    let open = s.ext.settings.access_menu.as_deref() == Some(session) && !s.access.paused(&s.owner);
    let title = tf("Access for {0}", &[name(s, session)]);
    let trigger = crate::widgets::keyboard_button(k.interactive(row().size(70., 26.).center()))
        .role("button")
        .label(&title)
        .disabled(s.access.paused(&s.owner))
        .child(text(t("Access…")).font(k.ty.ui_medium))
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            s.ext.settings.access_menu = (!open).then(|| target.clone());
            if !open && tx.by_keys() {
                tx.focus_when_shown("activity/default", true);
            }
        });
    let mut popup = Popover::new(format!("agent-access/{session}"))
        .label(&title)
        .trigger(trigger)
        .open(open)
        .content_key(CONTENT)
        .placement(Placement::Right)
        .gutter(2.)
        .padding(0.)
        .width(292.)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.ext.settings.access_menu = None)
        .on_key(|_: &mut Ink, e, tx| {
            match e.key {
                Key::Down => tx.focus_next_in(CONTENT, true),
                Key::Up => tx.focus_previous_in(CONTENT, true),
                _ => return false,
            }
            true
        });
    if open {
        let tab = s.tab_id;
        let design = tabs::title(s, tab);
        let target = session.to_owned();
        let usual = s.access.usual_level();
        let label = match usual {
            Level::Review => t("Review"),
            Level::Edit if ask => t("Ask to edit"),
            Level::Edit => t("Edit"),
        };
        let default = Button::new(tf("Use window default ({0})", &[label]))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut Ink| {
                s.ext.settings.access_menu = None;
                if current(s, tab, &target) && s.access.usual_level() == usual {
                    s.access.set_for(&target, &s.owner, None);
                }
            })
            .build(k)
            .key("activity/default");
        let mut sections = col().w_full().gap(10.).mt(8.).child(grant_group(
            s,
            session,
            None,
            tf(if ask { "Ask to edit {0}" } else { "Edit {0}" }, &[design]),
        ));
        for (comment, direction, frame) in assigned(s, session) {
            sections = sections.child(grant_group(
                s,
                session,
                Some(comment),
                tf("Only {0}, {1}", &[frame, direction]),
            ));
        }
        let body = col().w_full().px(8.).py(12.)
            .child(text(&title).font(ink().title).truncate().ml(8.))
            .child(detail(&tf("In {0}", &[design])).ml(8.).mt(4.))
            .child(default.mt(8.))
            .child(k.scroll_bar(sections.max_h((s.view.size[1]-178.).clamp(96.,288.)).scroll(ScrollSpec::default())))
            .child(text(t("Temporary access replaces this agent’s other edit permissions. It can only review elsewhere."))
                .font(k.ty.ui).color(k.c.text_muted).wrap().px(8.).mt(12.));
        popup = popup.child(body);
    }
    popup.pour_right(&menu_kit(), layer)
}

fn grant_group(s: &Ink, session: &str, comment: Option<&str>, title: String) -> El {
    let k = &*kit();
    let tab = s.tab_id;
    let mut group = col().w_full().shrink_by(0.).child(
        text(&title)
            .font(k.ty.ui_medium)
            .truncate()
            .help_when_truncated(title.clone())
            .ml(8.)
            .h(22.),
    );
    for (key, label, duration) in DURATIONS {
        let target = session.to_owned();
        let assignment = comment.map(str::to_owned);
        group = group.child(
            crate::widgets::keyboard_button(
                k.interactive(row().w_full().h(28.).items_center().pl(10.)),
            )
            .key(format!("grant/{key}/{}", comment.unwrap_or("design")))
            .role("button")
            .label(tf("{0}, {1}", &[&title, t(label)]))
            .child(text(t(label)).font(k.ty.ui))
            .on_press(move |s: &mut Ink| {
                s.ext.settings.access_menu = None;
                if !current(s, tab, &target) || s.access.paused(&s.owner) {
                    return;
                }
                if let Some(comment) = &assignment {
                    if !s
                        .access
                        .assign_variation(&target, &s.owner, comment, duration)
                    {
                        s.say(
                            t("Variation unavailable"),
                            t("Check the assignment in Review."),
                        );
                        return;
                    }
                } else {
                    s.access.grant_document(&target, &s.owner, duration);
                }
                if let Some(left) = s.access.grant(&target, &s.owner).and_then(|g| g.remaining) {
                    s.ext.settings.access_refresh.track(&target, left);
                }
            }),
        );
    }
    group
}

fn expiry(remaining: Option<Duration>) -> String {
    let Some(left) = remaining else {
        return t("Until disconnect").into();
    };
    let minutes = minutes_left(left);
    tf("{0} min left", &[&minutes.to_string()])
}

fn status(s: &Ink, session: &str, grant: Option<&GrantInfo>) -> Option<String> {
    let message = if let Some(g) = grant {
        let until = expiry(g.remaining);
        if let Some(id) = &g.variation {
            let assignments: Vec<_> = assigned(s, session).collect();
            let direction = assignments
                .iter()
                .find(|(comment, _, _)| *comment == id.as_str())
                .map_or(t("Variation"), |&(_, direction, frame)| {
                    if assignments.len() > 1 {
                        frame
                    } else {
                        direction
                    }
                });
            tf(
                if g.active {
                    "{0}, Editing, {1}"
                } else {
                    "{0}, Waiting for pickup, {1}"
                },
                &[direction, &until],
            )
        } else {
            tf("{0}, {1}", &[tabs::title(s, s.tab_id), &until])
        }
    } else if s.access.has_grant(session) {
        t("Access in another design").to_owned()
    } else {
        return None;
    };
    Some(message)
}
