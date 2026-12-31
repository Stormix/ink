use super::*;
use crate::wet::Pours;
mod review;

use crate::settings::Panel;
use crate::theme::menu_kit;
use crate::widgets::avatar;
use ink_agent::{GrantDuration, Level};
use ink_model::{Batch, Kind, Variation};
pub use review::is_ready;
use review::{Review, comparison};
pub(crate) use review::{group, keep_waiting, poll, reassign_waiting};
use rune::{Shadow, el};
use rune_kit::{Dialog, Kit, Select, SelectAppearance, SelectOption, SelectState, TextInput};

pub const EXPLORE: Action = Action {
    id: "explore-variations",
    title: "Explore variations…",
    group: Group::Selection,
    keys: "",
    words: "parallel agents versions directions alternatives",
    ready: |s| target(s).map(|_| ()),
    run: start,
};

#[derive(Default)]
pub(super) struct State {
    tab: u64,
    source: String,
    brief: TextEdit,
    rows: Vec<Direction>,
    grants: Vec<String>,
    connecting: bool,
    review: Option<Review>,
    error: String,
}

struct Direction {
    edit: TextEdit,
    // None needs an explicit choice. An empty session means "Any editor" on the wire.
    to: Option<String>,
    picker: SelectState,
}

fn target(s: &Ink) -> Result<&str, &'static str> {
    ready::single(s)?;
    let doc = s.full();
    let Some(selected) = s.single().and_then(|id| doc.nodes.get(id)) else {
        return Err("Select a frame first");
    };
    let shown = s.committed();
    if selected.kind != Kind::Frame || selected.shape.note.is_some() {
        return Err("Select a frame first");
    }
    if shown
        .item(&selected.id)
        .is_none_or(|item| item.locked || !item.visible)
    {
        return Err("Select a visible, unlocked frame");
    }
    let node = shown
        .ancestry(&selected.id)
        .last()
        .and_then(|root| doc.nodes.get(root))
        .ok_or("Select a frame first")?;
    if node.kind != Kind::Frame
        || !doc.roots.contains(&node.id)
        || node.component
        || node.locked
        || !node.visible
        || node.shape.note.is_some()
    {
        return Err("Select an unlocked top-level frame");
    }
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if n.component {
            return Err("Use instances instead of component definitions");
        }
        stack.extend(n.children.iter().filter_map(|id| doc.nodes.get(id)));
    }
    Ok(&node.id)
}

pub fn target_title(s: &Ink) -> Option<String> {
    let id = target(s).ok()?;
    if s.single() == Some(id) {
        return Some(t(EXPLORE.title).into());
    }
    let name = s.full().nodes[id].name.trim().replace(['\n', '\r'], " ");
    let name = if name.is_empty() {
        t("Untitled frame")
    } else {
        &name
    };
    Some(tf("Explore {0}…", &[name]))
}

fn document_editor(s: &Ink, session: &str) -> bool {
    s.access.standing_level(session, &s.owner) == Level::Edit
        || s.access
            .grant(session, &s.owner)
            .is_some_and(|g| g.active && g.variation.is_none())
}

fn editors(s: &Ink) -> impl Iterator<Item = &Presence> {
    agents(s).filter(|p| document_editor(s, &p.session))
}

pub(super) fn can_pick_up(s: &Ink, session: &str, comment: &str) -> bool {
    agents(s).any(|p| p.session == session)
        && (document_editor(s, session)
            || s.access
                .grant(session, &s.owner)
                .is_some_and(|g| g.variation.as_deref() == Some(comment)))
}

fn allow_copy(s: &mut Ink, session: &str, comment: &str) {
    if !s
        .access
        .assign_variation(session, &s.owner, comment, GrantDuration::Disconnect)
    {
        s.say(
            t("Edit access unavailable"),
            t("Check the assignment in Review, then allow edits in Agents."),
        );
    }
}

pub(super) fn recipients<'a>(
    s: &'a Ink,
    current: &'a str,
) -> impl Iterator<Item = (&'a str, String, bool)> {
    agents(s).filter_map(move |p| {
        let session = p.session.as_str();
        let needs_access = session != current && !document_editor(s, session);
        let label = if needs_access {
            if s.access.has_grant(session) {
                return None;
            }
            tf("{0}, Allow this copy until disconnect", &[&p.name])
        } else {
            p.name.clone()
        };
        Some((session, label, needs_access))
    })
}

fn direction(title: &str) -> Direction {
    Direction {
        edit: TextEdit::new(title),
        to: None,
        picker: SelectState::default(),
    }
}

fn start(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let Ok(source) = target(s) else {
        return;
    };
    let (brief, directions) = crate::chat::variation_inputs(s, source).unwrap_or_else(|| {
        (
            String::new(),
            if editors(s).next().is_none() && agents(s).count() == 1 {
                vec![t("Layout").into()]
            } else {
                vec![t("Layout").into(), t("Typography").into()]
            },
        )
    });
    let mut rows: Vec<_> = directions.iter().map(|title| direction(title)).collect();
    let mut recipients: Vec<_> = editors(s)
        .filter(|p| p.request.is_none())
        .map(|p| p.session.as_str())
        .collect();
    if recipients.is_empty() {
        if editors(s).next().is_some() {
            recipients.push("");
        } else if let [only] = agents(s).collect::<Vec<_>>().as_slice() {
            recipients.push(&only.session);
        }
    }
    for (r, session) in rows.iter_mut().zip(recipients.into_iter().cycle()) {
        r.to = Some(session.to_owned());
    }
    s.ext.requests.variations = State {
        source: source.to_owned(),
        tab: s.tab_id,
        brief: TextEdit::new(&brief),
        rows,
        ..Default::default()
    };
    settings::open(s, Panel::Variations, tx);
    tx.focus_when_shown("variants/brief", false);
}

pub fn closed(s: &mut Ink) {
    s.ext.requests.variations = State::default();
}

pub fn resume(s: &mut Ink) -> bool {
    let v = &mut s.ext.requests.variations;
    std::mem::take(&mut v.connecting) && v.tab == s.tab_id
}

fn can_draft(s: &Ink, v: &State) -> bool {
    v.tab == s.tab_id
        && target(s) == Ok(v.source.as_str())
        && v.rows.iter().all(|r| !r.edit.text.trim().is_empty())
}

fn assigned(s: &Ink, v: &State) -> bool {
    v.rows.iter().all(|r| match r.to.as_deref() {
        None => false,
        Some("") => editors(s).next().is_some(),
        Some(id) => agents(s).any(|p| p.session == id),
    })
}

fn reviewers<'a>(s: &'a Ink, v: &'a State) -> impl Iterator<Item = &'a Presence> {
    agents(s).filter(|p| {
        !document_editor(s, &p.session)
            && v.rows.iter().any(|r| r.to.as_deref() == Some(&p.session))
    })
}

fn access_problem(s: &Ink, v: &State) -> Option<&'static str> {
    for p in reviewers(s, v) {
        if s.access.has_grant(&p.session) {
            return Some(
                "This agent already has temporary access. Revoke it in Agents or choose another recipient.",
            );
        }
        if v.rows
            .iter()
            .filter(|r| r.to.as_deref() == Some(&p.session))
            .count()
            > 1
        {
            return Some(
                "Each reviewer can edit one copy. Choose another recipient or remove a direction.",
            );
        }
    }
    None
}

fn valid(s: &Ink, v: &State) -> bool {
    can_draft(s, v)
        && assigned(s, v)
        && access_problem(s, v).is_none()
        && reviewers(s, v).all(|p| v.grants.contains(&p.session))
}

fn draft(s: &mut Ink, tx: &mut Tx) {
    let v = &s.ext.requests.variations;
    if !can_draft(s, v) {
        return;
    }
    let brief = v.brief.text.trim().to_owned();
    let directions = v
        .rows
        .iter()
        .map(|r| r.edit.text.trim().to_owned())
        .collect();
    let source = v.source.clone();
    if crate::chat::draft_for_layer(s, &source, brief, directions, tx) {
        settings::close(s);
    } else {
        s.ext.requests.variations.error =
            t("Finish dictation or text input in Chat, then try again.").into();
    }
}

fn create(s: &mut Ink, tx: &mut Tx) {
    let v = &s.ext.requests.variations;
    if !valid(s, v) {
        return;
    }
    let snap = s.owner.snapshot();
    let doc = &snap.document;
    let available = |to: &str| {
        snap.presence.iter().any(|p| {
            p.accepts_requests
                && (to.is_empty() || p.session == to)
                && (document_editor(s, &p.session)
                    || (!to.is_empty()
                        && v.grants.iter().any(|id| id == to)
                        && !s.access.has_grant(to)))
        })
    };
    if doc.revision != s.revision()
        || !v
            .rows
            .iter()
            .all(|r| r.to.as_deref().is_some_and(available))
    {
        s.ext.requests.variations.error =
            t("The design or assignment changed. Review it and try again.").into();
        return;
    }
    let Some(offsets) = ink_agent::variation_offsets(&snap, &v.source, v.rows.len()) else {
        s.ext.requests.variations.error = t("No room for this set on the canvas").into();
        return;
    };
    let source = &doc.nodes[&v.source];
    let set = review::new_round(s, &v.source);
    let round = review::round_label(s, &set);
    let mut comments = doc.comments.clone();
    let mut commands = vec![];
    let mut grants = vec![];
    let time = now();
    for (i, (r, offset)) in v.rows.iter().zip(offsets).enumerate() {
        let copy = new_id("frame");
        let direction = r.edit.text.trim();
        let name = format!("{} — {round} — {direction}", source.name);
        commands.push(Command::Duplicate {
            id: v.source.clone(),
            new_id: copy.clone(),
            offset,
        });
        commands.push(Command::Update {
            id: copy.clone(),
            patch: patch([("name", json!(name))]),
        });
        let id = new_id("variation");
        if let Some(to) = &r.to
            && v.grants.contains(to)
            && !document_editor(s, to)
        {
            grants.push((to.clone(), id.clone()));
        }
        comments.push(Comment {
            id,
            page_id: s.page_id.clone(),
            node_id: Some(copy),
            position: point(
                s.committed()
                    .local(&v.source)
                    .map_or(source.width, |r| r.width),
                0.,
            ),
            author: "User".into(),
            session: HUMAN.into(),
            request_to: r.to.clone(),
            text: format!("{}\n{}", direction, v.brief.text.trim())
                .trim()
                .to_owned(),
            created_at: time,
            updated_at: time,
            variation: Some(Variation {
                set: set.clone(),
                source: v.source.clone(),
                direction: direction.into(),
                order: i as u8,
                stopped: false,
            }),
            ..Default::default()
        });
    }
    commands.push(Command::SetDocument {
        patch: patch([("comments", json!(comments))]),
    });
    let batch = Batch {
        author: HUMAN.into(),
        request_id: new_id("explore"),
        base_revision: doc.revision,
        label: "Explore variations".into(),
        commands,
    };
    let page = s.page_id.clone();
    if s.apply_current(&page, batch, None) {
        for (session, comment) in grants {
            allow_copy(s, &session, &comment);
        }
        settings::close(s);
        s.request_review = None;
        chrome::show_requests(s, tx);
        tx.scroll_to_instant("request-list", 0., 0.);
    } else {
        s.ext.requests.variations.error =
            t("Couldn’t create variations. Check the frame and try again.").into();
    }
}

pub(super) fn stop(s: &mut Ink, id: &str) {
    commit(s, "Stop variation", |comments| {
        let c = comments
            .iter_mut()
            .find(|c| c.id == id && c.pending_request())?;
        c.variation.as_mut()?.stopped = true;
        c.updated_at = now();
        Some(())
    });
}

fn discard(s: &mut Ink, id: &str, revision: u64) {
    let mut comments = s.full().comments.clone();
    let Some(c) = comments
        .iter_mut()
        .find(|c| c.id == id && !c.resolved && c.variation.is_some())
    else {
        return;
    };
    let Some(root) = c.node_id.clone().filter(|id| s.full().roots.contains(id)) else {
        return;
    };
    let page = c.page(s.full()).to_owned();
    c.resolved = true;
    c.updated_at = now();
    let commands = vec![
        Command::Delete { id: root },
        Command::SetDocument {
            patch: patch([("comments", json!(comments))]),
        },
    ];
    let batch = Batch {
        author: HUMAN.into(),
        request_id: new_id("discard"),
        base_revision: revision,
        label: "Discard variation".into(),
        commands,
    };
    if !s.apply_current(&page, batch, Some(id)) {
        s.ext.requests.variations.error =
            t("The design or assignment changed. Review it and try again.").into();
    }
    if let Some(review) = &mut s.ext.requests.variations.review {
        review.discard = None;
    }
}

fn keyboard_control(control: El) -> El {
    control
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 1., kit().c.border_focus)
}

fn hint(words: impl Into<String>) -> El {
    let k = &*kit();
    text(words.into())
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
}

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let v = &s.ext.requests.variations;
    let mut popups = vec![];
    let (title, width, (body, footer)) = if let Some(review) = &v.review {
        (
            format!(
                "{}, {}",
                t("Compare variations"),
                review::round_label(s, &review.set)
            ),
            1240.,
            comparison(s, review, &mut popups),
        )
    } else {
        (
            t("Explore variations").to_owned(),
            560.,
            compose(s, v, &mut popups),
        )
    };
    let title = match s.full().nodes.get(&v.source) {
        Some(node) => format!("{title}, {}", node.name),
        None => title,
    };
    let body = col()
        .key("variations/body")
        .w_full()
        .shrink()
        .min_h(0.)
        .max_h((s.view.size[1] - 158.).max(140.))
        .scroll(ScrollSpec::default())
        .child(body)
        .children((!v.error.is_empty()).then(|| {
            text(v.error.as_str())
                .key("error")
                .padding(16.)
                .font(k.ty.ui)
                .color(k.c.danger.fg)
                .wrap()
        }));
    Dialog::new("variations", title)
        .open(true)
        .fit()
        .body_padded(false)
        .width((s.view.size[0] - 32.).min(width))
        .child(k.scroll_bar(body))
        .footer(footer)
        .on_close(settings::close)
        .build(k, layer);
    layer.extend(popups);
}

const AGENT_WIDTH: f32 = 190.;

fn recipient(s: &Ink, i: usize, r: &Direction, popups: &mut Vec<El>) -> El {
    let k = &*kit();
    let any = editors(s).next().is_some();
    let options = any
        .then(|| SelectOption::new("", t("Any editor")))
        .into_iter()
        .chain(agents(s).map(|p| {
            let state = if !document_editor(s, &p.session) {
                "Review only"
            } else if p.request.is_some() {
                "Busy"
            } else {
                "Available"
            };
            SelectOption::new(&p.session, format!("{}, {}", p.name, t(state)))
        }));
    let colors: Vec<_> = agents(s)
        .map(|p| (p.session.clone(), s.colors.pair(&p.session)))
        .collect();
    let picker = Select::options(format!("recipient/{i}"), options)
        .label(tf("Agent for {0}", &[&r.edit.text]))
        .appearance(SelectAppearance::Field)
        .width(AGENT_WIDTH)
        .menu_min_width(AGENT_WIDTH)
        .press_on_return(true)
        .option_leading(move |opt| {
            let color = colors.iter().find(|(id, _)| id == opt.id);
            Some(color.map_or_else(
                || el().size(8., 8.),
                |(_, color)| crate::theme::stripe(*color),
            ))
        })
        .current(r.to.as_deref())
        .open_state(&r.picker, move |s: &mut Ink| {
            &mut s.ext.requests.variations.rows[i].picker
        })
        .on_choose(move |s: &mut Ink, id, _| {
            let v = &mut s.ext.requests.variations;
            v.rows[i].to = Some(id.to_owned());
            v.grants.clear();
            v.error.clear();
        });
    let picker = if r.to.is_none() {
        picker.placeholder(t("Choose recipient"))
    } else if r.to.as_deref() == Some("") && any {
        picker.leading(
            row()
                .size(17., 17.)
                .center()
                .child(icon(&icons::AGENT, 16.).color(k.c.icon_base)),
        )
    } else if let Some(p) = agents(s).find(|p| Some(p.session.as_str()) == r.to.as_deref()) {
        let label = if !document_editor(s, &p.session) {
            format!("{}, {}", p.name, t("Review only"))
        } else {
            p.name.clone()
        };
        picker
            .current_label(Some(label))
            .leading(avatar(s, &p.session, &p.name))
    } else {
        picker.invalid(true).placeholder(t("Unavailable"))
    };
    // The dialog has the same fill as the menu.
    let mut menu = Kit::clone(k);
    menu.elevation.floating = menu_kit().elevation.floating.clone();
    let edge = Shadow {
        spread: 1.,
        color: k.c.border_base,
        ..Shadow::default()
    };
    menu.elevation.floating.insert(0, edge);
    picker.pour(&menu, popups)
}

fn compose(s: &Ink, v: &State, popups: &mut Vec<El>) -> (El, El) {
    let k = &*kit();
    let connected = agents(s).next().is_some();
    let brief = TextArea::new(&v.brief)
        .label(t("Shared brief"))
        .placeholder(t("What should all versions have in common?"))
        .width(None)
        .auto_grow(2, 4)
        .on_edit(|s: &mut Ink| &mut s.ext.requests.variations.brief)
        .build(k);
    let label = |title| text(t(title)).font(k.ty.ui_medium).color(k.c.text_base);
    let mut list = col().w_full().gap(8.).child(
        row()
            .w_full()
            .gap(8.)
            .child(label("Direction").grow(1.))
            .children(connected.then(|| label("Recipient").w(AGENT_WIDTH)))
            .children((v.rows.len() > 1).then(|| el().w(22.).key("remove-space"))),
    );
    for (i, r) in v.rows.iter().enumerate() {
        let field = TextInput::new(&r.edit)
            .width(None)
            .label(tf("Direction {0}", &[&(i + 1).to_string()]))
            .on_edit(move |s: &mut Ink| &mut s.ext.requests.variations.rows[i].edit)
            .build(k)
            .key(format!("variants/direction/{i}"));
        let mut line = row()
            .key(format!("row/{i}"))
            .w_full()
            .gap(8.)
            .items_center()
            .child(col().grow(1.).min_w(0.).child(field))
            .children(connected.then(|| recipient(s, i, r, popups)));
        if v.rows.len() > 1 {
            line = line.child(keyboard_control(mini(
                format!("remove/{i}"),
                &icons::CLOSE,
                "Remove direction",
                move |s, _| {
                    s.ext.requests.variations.rows.remove(i);
                    s.ext.requests.variations.grants.clear();
                },
            )));
        }
        list = list.child(line);
    }
    let no_editors = editors(s).next().is_none();
    let mut tools = row().key("add").w_full().items_center().gap(8.);
    if v.rows.len() < 4 {
        tools = tools.child(
            Button::new(t("Add direction"))
                .variant(ButtonVariant::Ghost)
                .leading_with(|color| icon(&icons::PLUS, 16.).color(color))
                .on_press(|s: &mut Ink, tx: &mut Tx| {
                    let rows = &mut s.ext.requests.variations.rows;
                    let i = rows.len();
                    let mut next = ["Layout", "Typography", "Free exploration", "Colour"]
                        .into_iter()
                        .map(|name| direction(t(name)))
                        .find(|new| !rows.iter().any(|r| r.edit.text == new.edit.text))
                        .unwrap_or_else(|| direction(""));
                    if rows.iter().all(|r| r.to == rows[0].to) {
                        next.to.clone_from(&rows[0].to);
                    }
                    rows.push(next);
                    tx.focus_when_shown(format!("variants/direction/{i}"), false);
                })
                .build(k)
                .key("direction/add")
                .px(8.),
        );
    }
    if no_editors {
        tools = tools.child(el().grow(1.)).child(
            Button::new(t("Connect an agent"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Ink, tx: &mut Tx| {
                    let v = &mut s.ext.requests.variations;
                    v.grants.clear();
                    v.connecting = true;
                    settings::open(s, Panel::Connect, tx);
                })
                .build(k)
                .key("variation/connect"),
        );
    }
    if no_editors || v.rows.len() < 4 {
        list = list.child(tools);
    }
    let mut body = col()
        .w_full()
        .px(16.)
        .pb(12.)
        .gap(12.)
        .child(
            col()
                .w_full()
                .gap(6.)
                .child(label("Shared brief"))
                .child(col().key("variants/brief").w_full().child(brief)),
        )
        .child(list);
    let problem = access_problem(s, v);
    let needs_access = problem.is_none() && reviewers(s, v).next().is_some();
    if !connected {
        body = body
            .child(hint(t("Draft in Chat or connect an agent to queue copies.")).key("connect"));
    } else if !assigned(s, v) {
        body = body
            .child(hint(t("Choose a connected recipient for each direction.")).key("unavailable"));
    } else if let Some(message) = problem {
        body = body.child(hint(t(message)).key("access-problem"));
    } else if let Some(existing) = review::existing_round(s, v) {
        body = body.child(existing);
    } else if !needs_access {
        body = body.child(
            hint(t(
                "Copy the handoff from Review. Each editor takes one request at a time.",
            ))
            .key("pickup"),
        );
    }
    let action = Button::new(if needs_access {
        crate::settings::tn(
            v.rows.len(),
            "Allow edits & queue {0} copy",
            "Allow edits & queue {0} copies",
        )
    } else {
        crate::settings::tn(
            v.rows.len(),
            "Create {0} copy & queue",
            "Create {0} copies & queue",
        )
    })
    .variant(ButtonVariant::Contrast)
    .disabled(!valid(s, v))
    .on_press(create)
    .build(k)
    .key("variation/create");
    let footer = row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(
            Button::new(t("Draft in Chat"))
                .variant(if !connected {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .disabled(!can_draft(s, v))
                .on_press(draft)
                .build(k)
                .key("variation/draft")
                .help(t(
                    "Review the frame and brief in Chat before sending. No copies will be queued.",
                )),
        )
        .child(el().grow(1.))
        .child(
            Button::new(t("Cancel"))
                .variant(ButtonVariant::Ghost)
                .on_press(settings::close)
                .build(k)
                .key("variation/cancel"),
        )
        .children(connected.then_some(action));
    if needs_access {
        return (
            body,
            col()
                .w_full()
                .gap(12.)
                .child(access_confirmation(s, v))
                .child(footer),
        );
    }
    (body, footer)
}

fn access_confirmation(s: &Ink, v: &State) -> El {
    let k = &*kit();
    let mut access = col().key("variation/access").w_full().gap(4.);
    for (i, p) in reviewers(s, v).enumerate() {
        let session = p.session.clone();
        let checked = v.grants.contains(&session);
        let Some(row) = v.rows.iter().find(|r| r.to.as_deref() == Some(&session)) else {
            continue;
        };
        access = access.child(
            rune_kit::Checkbox::new(checked)
                .label(tf(
                    "Allow {0} to edit only {1}",
                    &[&p.name, row.edit.text.trim()],
                ))
                .wrap_anywhere()
                .on_toggle(move |s: &mut Ink| {
                    let grants = &mut s.ext.requests.variations.grants;
                    if checked {
                        grants.retain(|id| id != &session);
                    } else {
                        grants.push(session.clone());
                    }
                })
                .build(k)
                .key(format!("variation/allow/{i}")),
        );
    }
    access.child(hint(t(
        "Access starts at pickup and ends on completion or disconnect. Manage it in Agents.",
    )))
}
