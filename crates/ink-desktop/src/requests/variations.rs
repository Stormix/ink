use super::*;
mod review;

use crate::settings::Panel;
use ink_agent::Level;
use ink_model::{Batch, Kind, Variation};
use review::{Review, comparison};
pub(crate) use review::{group, poll};
use rune::el;
use rune_kit::{Dialog, TextInput};

pub const EXPLORE: Action = Action {
    id: "explore-variations",
    title: "Explore variations…",
    group: Group::Selection,
    keys: "",
    words: "parallel agents versions directions alternatives",
    ready: eligible,
    run: start,
};

#[derive(Default)]
pub(super) struct State {
    tab: u64,
    source: String,
    brief: TextEdit,
    rows: Vec<Direction>,
    connecting: bool,
    review: Option<Review>,
    error: String,
}

struct Direction {
    edit: TextEdit,
    to: String,
}

fn eligible(s: &Ink) -> Result<(), &'static str> {
    ready::single(s)?;
    let doc = s.full();
    let Some(node) = s.single().and_then(|id| doc.nodes.get(id)) else {
        return Err("Select a frame first");
    };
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
    Ok(())
}

fn editors(s: &Ink) -> impl Iterator<Item = &Presence> {
    agents(s).filter(|p| s.access.level(&p.session) == Level::Edit)
}

fn direction(i: usize) -> Direction {
    let title = ["Layout", "Typography", "Free exploration", "Color"][i];
    Direction {
        edit: TextEdit::new(t(title)),
        to: String::new(),
    }
}

fn start(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() || eligible(s).is_err() {
        return;
    }
    let mut rows = vec![direction(0), direction(1)];
    for (r, p) in rows
        .iter_mut()
        .zip(editors(s).filter(|p| p.request.is_none()))
    {
        r.to.clone_from(&p.session);
    }
    s.ext.requests.variations = State {
        source: s.single().unwrap().to_owned(),
        tab: s.tab_id,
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

fn valid(s: &Ink, v: &State) -> bool {
    v.tab == s.tab_id
        && s.single() == Some(v.source.as_str())
        && eligible(s).is_ok()
        && editors(s).next().is_some()
        && v.rows.iter().all(|r| {
            !r.edit.text.trim().is_empty()
                && (r.to.is_empty() || editors(s).any(|p| p.session == r.to))
        })
}

fn create(s: &mut Ink, tx: &mut Tx) {
    let v = &s.ext.requests.variations;
    if !valid(s, v) {
        return;
    }
    let snap = s.owner.snapshot();
    let doc = &snap.document;
    if doc.revision != s.revision()
        || v.rows
            .iter()
            .any(|r| !r.to.is_empty() && !snap.presence.iter().any(|p| p.session == r.to))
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
    let set = new_id("variations");
    let mut comments = doc.comments.clone();
    let mut commands = vec![];
    let time = now();
    for (i, (r, offset)) in v.rows.iter().zip(offsets).enumerate() {
        let copy = new_id("frame");
        let direction = r.edit.text.trim();
        let name = format!("{} · {}", source.name, direction);
        commands.push(Command::Duplicate {
            id: v.source.clone(),
            new_id: copy.clone(),
            offset,
        });
        commands.push(Command::Update {
            id: copy.clone(),
            patch: patch([("name", json!(name))]),
        });
        comments.push(Comment {
            id: new_id("variation"),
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
            request_to: Some(r.to.clone()),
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
    if s.apply_variations(&page, batch, None) {
        settings::close(s);
        chrome::show_requests(s, tx);
    } else {
        s.ext.requests.variations.error =
            t("Couldn’t create variations. Check the frame and try again.").into();
    }
}

fn stop(s: &mut Ink, id: &str) {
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
    if !s.apply_variations(&page, batch, Some(id)) {
        s.ext.requests.variations.error =
            t("The design or assignment changed. Review it and try again.").into();
    }
    if let Some(review) = &mut s.ext.requests.variations.review {
        review.discard = None;
    }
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
    let (title, width, body) = if let Some(review) = &v.review {
        ("Compare variations", 1240., comparison(s, review))
    } else {
        ("Explore variations", 560., compose(s, v))
    };
    let body = col()
        .w_full()
        .px(16.)
        .pb(16.)
        .gap(12.)
        .child(body)
        .children((!v.error.is_empty()).then(|| {
            text(v.error.as_str())
                .font(k.ty.ui)
                .color(k.c.danger.fg)
                .wrap()
        }));
    Dialog::new("variations", t(title))
        .open(true)
        .fit()
        .body_padded(false)
        .width((s.view.size[0] - 32.).min(width))
        .child(
            k.scroll_bar(
                col()
                    .key("variations/body")
                    .w_full()
                    .max_h((s.view.size[1] - 150.).max(140.))
                    .scroll(ScrollSpec::default())
                    .child(body),
            ),
        )
        .on_close(settings::close)
        .build(k, layer);
}

fn compose(s: &Ink, v: &State) -> El {
    let k = &*kit();
    let brief = TextArea::new(&v.brief)
        .label(t("Shared brief"))
        .placeholder(t("What should all versions have in common?"))
        .width(None)
        .auto_grow(2, 4)
        .on_edit(|s: &mut Ink| &mut s.ext.requests.variations.brief)
        .build(k);
    let mut body = col()
        .w_full()
        .gap(12.)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.)
                .child(
                    text(t("Shared brief"))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(layer_name(s, &v.source).min_w(0.).shrink()),
        )
        .child(col().key("variants/brief").w_full().child(brief));
    for (i, r) in v.rows.iter().enumerate() {
        let field = TextInput::new(&r.edit)
            .width(None)
            .label(tf("Direction {0}", &[&(i + 1).to_string()]))
            .on_edit(move |s: &mut Ink| &mut s.ext.requests.variations.rows[i].edit)
            .build(k)
            .key(format!("direction/{i}"));
        let mut line = row()
            .w_full()
            .gap(10.)
            .items_center()
            .child(col().grow(1.).min_w(0.).child(field));
        if v.rows.len() > 2 {
            line = line.child(mini(
                format!("remove/{i}"),
                &icons::CLOSE,
                "Remove direction",
                move |s, _| {
                    s.ext.requests.variations.rows.remove(i);
                },
            ));
        }
        let mut recipients = RadioGroup::new()
            .key(format!("recipient/{i}"))
            .label(t("Send to"))
            .hide_label()
            .gap(12.);
        if editors(s)
            .map(|p| p.name.chars().count() + 16)
            .sum::<usize>()
            <= 48
        {
            recipients = recipients.horizontal();
        }
        for (session, name) in
            std::iter::once(("", t("Any editor").to_owned())).chain(editors(s).map(|p| {
                let state = if p.request.is_some() {
                    "Busy"
                } else {
                    "Available"
                };
                (p.session.as_str(), format!("{} · {}", p.name, t(state)))
            }))
        {
            let id = session.to_owned();
            recipients = recipients.item(
                RadioItem::new(name, r.to == id)
                    .key(format!("recipient/{i}/{session}"))
                    .on_select(move |s: &mut Ink| {
                        s.ext.requests.variations.rows[i].to.clone_from(&id)
                    }),
            );
        }
        body = body.child(
            col()
                .w_full()
                .key(format!("row/{i}"))
                .gap(8.)
                .child(
                    text(tf("Direction {0}", &[&(i + 1).to_string()]))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(line)
                .child(recipients.build(k)),
        );
    }
    if v.rows.len() < 4 {
        body = body.child(
            row().child(
                Button::new(t("Add direction"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut Ink| {
                        let rows = &mut s.ext.requests.variations.rows;
                        rows.push(direction(rows.len()));
                    })
                    .build(k)
                    .key("direction/add"),
            ),
        );
    }
    let n = editors(s).count();
    if agents(s).count() > n {
        body = body.child(hint(t("Review-only agents can’t take variations.")));
    }
    if n == 0 {
        body = body.child(hint(t(
            "Connect an agent with edit access to create variations.",
        )));
    } else if v
        .rows
        .iter()
        .any(|r| !r.to.is_empty() && !editors(s).any(|p| p.session == r.to))
    {
        body = body.child(hint(t(
            "An editor is unavailable. Choose another recipient.",
        )));
    } else if n < v.rows.len()
        || v.rows
            .iter()
            .enumerate()
            .any(|(i, r)| !r.to.is_empty() && v.rows[..i].iter().any(|other| other.to == r.to))
    {
        body = body.child(hint(t(
            "Each editor takes one variation at a time. Remaining requests wait.",
        )));
    }
    let action = if n == 0 {
        Button::new(t("Connect an agent"))
            .on_press(|s: &mut Ink, tx: &mut Tx| {
                s.ext.requests.variations.connecting = true;
                settings::open(s, Panel::Connect, tx);
            })
            .build(k)
            .key("variation/connect")
    } else {
        Button::new(t("Create variations"))
            .variant(ButtonVariant::Contrast)
            .disabled(!valid(s, v))
            .on_press(create)
            .build(k)
            .key("variation/create")
    };
    body.child(
        row()
            .w_full()
            .gap(8.)
            .child(el().grow(1.))
            .child(Button::new(t("Cancel")).on_press(settings::close).build(k))
            .child(action),
    )
}
