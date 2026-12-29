use super::*;
use ink_agent::{ChatAccess, GrantDuration, GrantInfo, Level};
use rune_kit::{Select, SelectAppearance, SelectOption};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const DURATIONS: [(&str, &str, GrantDuration); 4] = [
    ("15m", "15 minutes", GrantDuration::Minutes15),
    ("1h", "1 hour", GrantDuration::Hour),
    ("4h", "4 hours", GrantDuration::Hours4),
    ("disconnect", "Until disconnect", GrantDuration::Disconnect),
];

/// Keep the countdown and Chat's access label current even after the popover closes.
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

pub(super) fn picker(s: &Ink, session: &str, grant: Option<&GrantInfo>, layer: &mut Vec<El>) -> El {
    let ask = match s.chat.session_access(session) {
        Some(ChatAccess::Plan | ChatAccess::ReviewOnly) => {
            return text(t("Review only"))
                .font(kit().ty.ui_medium)
                .color(kit().c.text_muted)
                .help(t("This chat can only inspect the canvas."));
        }
        Some(ChatAccess::AskToEdit) => true,
        Some(ChatAccess::Edit) | None => false,
    };
    let edit = t(if ask { "Ask to edit" } else { "Can edit" });
    let review = t("Review only");
    let usual = match s.access.usual_level() {
        Level::Edit => edit,
        Level::Review => review,
    };
    let current = match s.access.level_override(session) {
        None => "default",
        Some(Level::Edit) => "edit",
        Some(Level::Review) => "review",
    };
    let window = t("This window");
    let mut options = vec![
        SelectOption::new("default", tf("Default · {0}", &[usual])).group(window),
        SelectOption::new("review", review).group(window),
        SelectOption::new("edit", edit).group(window),
    ];
    let document = t(if ask {
        "Ask to edit this document"
    } else {
        "Edit this document"
    });
    let open = s.ext.settings.access_menu.as_deref() == Some(session);
    let mut temporary = |comment: &str, label: &str| {
        options.extend(DURATIONS.into_iter().map(|(key, duration, _)| {
            SelectOption::new(format!("{key}/{comment}"), t(duration))
                .detail(label)
                .group(t("Temporary access"))
        }));
    };
    if open {
        temporary("", document);
        let assignments: Vec<_> = assigned(s, session).collect();
        for (index, &(id, direction, frame)) in assignments.iter().enumerate() {
            let label = if assignments.len() > 1 {
                tf("Edit copy {0} · {1}", &[&(index + 1).to_string(), frame])
            } else {
                tf("Edit variation · {0}", &[direction])
            };
            temporary(id, &label);
        }
    }
    let label = grant.map(|g| {
        if g.variation.is_some() {
            t("Edit variation")
        } else {
            document
        }
    });
    let target = session.to_owned();
    let id = target.clone();
    let tab = s.tab_id;
    Select::options(format!("agent-access/{session}"), options)
        .label(tf("Access for {0}", &[name(s, session)]))
        .current(grant.is_none().then_some(current))
        .current_label(label)
        // Rune exposes the option detail to accessibility but doesn't paint it.
        .option_leading(|opt| {
            let scope = opt.detail?;
            let k = menu_kit();
            Some(
                text(scope)
                    .w(164.)
                    .font(k.ty.ui_compact)
                    .color(k.c.text_base)
                    .truncate()
                    .help_when_truncated(scope),
            )
        })
        .appearance(SelectAppearance::Field)
        .width(186.)
        .menu_min_width(328.)
        .max_height(416.)
        .press_on_return(true)
        .step_closed(false)
        .key_repeat(false)
        .open(open)
        .on_toggle(move |s: &mut Ink| s.ext.settings.access_menu = (!open).then(|| id.clone()))
        .on_close(|s: &mut Ink| s.ext.settings.access_menu = None)
        .on_choose(move |s: &mut Ink, value, _| {
            s.ext.settings.access_menu = None;
            if s.tab_id != tab
                || !s
                    .owner
                    .snapshot()
                    .presence
                    .iter()
                    .any(|p| p.session == target)
            {
                return;
            }
            match value {
                "default" => s.access.set_override(&target, None),
                "review" => s.access.set_level(&target, Level::Review),
                "edit" => s.access.set_level(&target, Level::Edit),
                _ => {
                    let Some((key, comment)) = value.split_once('/') else {
                        return;
                    };
                    let Some((_, _, duration)) = DURATIONS.into_iter().find(|(k, _, _)| *k == key)
                    else {
                        return;
                    };
                    if comment.is_empty() {
                        s.access.grant_document(&target, &s.owner, duration);
                    } else if !s
                        .access
                        .assign_variation(&target, &s.owner, comment, duration)
                    {
                        s.say(
                            t("Variation unavailable"),
                            t("Check the assignment in Review."),
                        );
                        return;
                    }
                    if let Some(left) = s.access.grant(&target, &s.owner).and_then(|g| g.remaining)
                    {
                        s.ext.settings.access_refresh.track(&target, left);
                    }
                }
            }
        })
        .build(&menu_kit(), layer)
}

fn expiry(remaining: Option<Duration>) -> String {
    let Some(left) = remaining else {
        return t("Until disconnect").into();
    };
    let minutes = minutes_left(left);
    tf("{0} min left", &[&minutes.to_string()])
}

pub(super) fn status(s: &Ink, session: &str, grant: Option<&GrantInfo>) -> Option<El> {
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
                    "{0} · Editing · {1}"
                } else {
                    "{0} · Waiting for pickup · {1}"
                },
                &[direction, &until],
            )
        } else {
            until
        }
    } else if s.access.has_grant(session) {
        t("Temporary access in another document").to_owned()
    } else {
        return None;
    };
    let k = &*kit();
    let target = session.to_owned();
    Some(
        row()
            .key(format!("grant/{session}"))
            .h(28.)
            .pl(38.)
            .pr(12.)
            .gap(8.)
            .items_center()
            .child(
                text(&message)
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .grow(1.)
                    .min_w(0.)
                    .truncate()
                    .help_when_truncated(&message),
            )
            .child(
                Button::new(t("Revoke"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut Ink, tx: &mut Tx| {
                        s.access.revoke(&target);
                        tx.focus(format!("agent-access/{target}-trigger"), false);
                    })
                    .build(k)
                    .key(format!("revoke/{session}"))
                    .label(tf("Revoke temporary access for {0}", &[name(s, session)])),
            ),
    )
}
