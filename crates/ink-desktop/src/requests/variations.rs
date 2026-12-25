use super::*;
mod review;

use crate::settings::Panel;
use crate::theme::menu_kit;
use crate::widgets::avatar;
use ink_agent::Level;
use ink_model::{Batch, Kind, Variation};
use review::{Review, comparison};
pub(crate) use review::{group, poll};
use rune::{Shadow, el};
use rune_kit::{
    ControlSize, Dialog, Kit, Select, SelectAppearance, SelectOption, SelectState, TextInput,
};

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
    picker: SelectState,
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
    let title = ["Layout", "Typography", "Free exploration", "Colour"][i];
    Direction {
        edit: TextEdit::new(t(title)),
        to: String::new(),
        picker: SelectState::default(),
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
        let name = format!("{}: {}", source.name, direction);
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
            "Compare variations",
            1240.,
            comparison(s, review, &mut popups),
        )
    } else {
        ("Explore variations", 560., compose(s, v, &mut popups))
    };
    let title = match s.full().nodes.get(&v.source) {
        Some(node) => format!("{}: {}", t(title), node.name),
        None => t(title).to_owned(),
    };
    let body = col()
        .key("variations/body")
        .w_full()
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
    let options =
        std::iter::once(SelectOption::new("", t("Any editor"))).chain(editors(s).map(|p| {
            let state = if p.request.is_some() {
                "Busy"
            } else {
                "Available"
            };
            SelectOption::new(&p.session, format!("{}, {}", p.name, t(state)))
        }));
    let colors: Vec<_> = editors(s)
        .map(|p| (p.session.clone(), s.colors.color(&p.session)))
        .collect();
    let picker = Select::options(format!("recipient/{i}"), options)
        .label(tf("Agent for {0}", &[&r.edit.text]))
        .appearance(SelectAppearance::Field)
        .width(AGENT_WIDTH)
        .menu_min_width(AGENT_WIDTH)
        .press_on_return(true)
        .option_leading(move |opt| {
            let color = colors.iter().find(|(id, _)| id == opt.id);
            Some(color.map_or_else(|| el().size(8., 8.), |(_, color)| dot(*color, 8.)))
        })
        .current(Some(&r.to))
        .disabled(editors(s).next().is_none())
        .open_state(&r.picker, move |s: &mut Ink| {
            &mut s.ext.requests.variations.rows[i].picker
        })
        .on_choose(move |s: &mut Ink, id, _| s.ext.requests.variations.rows[i].to = id.to_owned());
    let picker = if r.to.is_empty() {
        picker.leading(
            row()
                .size(17., 17.)
                .center()
                .child(icon(&icons::AGENT, 14.).color(k.c.icon_base)),
        )
    } else if let Some(p) = editors(s).find(|p| p.session == r.to) {
        picker
            .current_label(Some(&p.name))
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
    picker.build(&menu, popups)
}

fn compose(s: &Ink, v: &State, popups: &mut Vec<El>) -> (El, El) {
    let k = &*kit();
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
            .child(label("Agent").w(AGENT_WIDTH))
            .children((v.rows.len() > 2).then(|| el().w(22.).key("remove-space"))),
    );
    for (i, r) in v.rows.iter().enumerate() {
        let field = TextInput::new(&r.edit)
            .width(None)
            .label(tf("Direction {0}", &[&(i + 1).to_string()]))
            .on_edit(move |s: &mut Ink| &mut s.ext.requests.variations.rows[i].edit)
            .build(k)
            .key(format!("direction/{i}"));
        let mut line = row()
            .key(format!("row/{i}"))
            .w_full()
            .gap(8.)
            .items_center()
            .child(col().grow(1.).min_w(0.).child(field))
            .child(recipient(s, i, r, popups));
        if v.rows.len() > 2 {
            line = line.child(keyboard_control(mini(
                format!("remove/{i}"),
                &icons::CLOSE,
                "Remove direction",
                move |s, _| {
                    s.ext.requests.variations.rows.remove(i);
                },
            )));
        }
        list = list.child(line);
    }
    if v.rows.len() < 4 {
        list = list.child(
            row().key("add").child(
                Button::new(t("Add direction"))
                    .variant(ButtonVariant::Ghost)
                    .leading_with(|color| icon(&icons::PLUS, 14.).color(color))
                    .on_press(|s: &mut Ink, tx: &mut Tx| {
                        let rows = &mut s.ext.requests.variations.rows;
                        let i = rows.len();
                        let next = (0..4)
                            .map(direction)
                            .find(|new| !rows.iter().any(|r| r.edit.text == new.edit.text))
                            .unwrap_or_else(|| direction(i));
                        rows.push(next);
                        tx.focus_when_shown(format!("direction/{i}"), false);
                    })
                    .build(k)
                    .key("direction/add")
                    .px(8.),
            ),
        );
    }
    let mut body = col()
        .w_full()
        .px(16.)
        .pb(16.)
        .gap(16.)
        .child(
            col()
                .w_full()
                .gap(6.)
                .child(label("Shared brief"))
                .child(col().key("variants/brief").w_full().child(brief)),
        )
        .child(list);
    let n = editors(s).count();
    if agents(s).count() > n {
        body = body.child(hint(t("Review-only agents can’t take variations.")).key("review-only"));
    }
    if n == 0 {
        body = body.child(
            hint(t("Connect an agent with edit access to create variations.")).key("connect"),
        );
    } else if v
        .rows
        .iter()
        .any(|r| !r.to.is_empty() && !editors(s).any(|p| p.session == r.to))
    {
        body = body.child(
            hint(t("An editor is unavailable. Choose another recipient.")).key("unavailable"),
        );
    } else if editors(s).filter(|p| p.request.is_none()).count() < v.rows.len()
        || v.rows.iter().enumerate().any(|(i, r)| {
            !r.to.is_empty()
                && (v.rows[..i].iter().any(|other| other.to == r.to)
                    || editors(s).any(|p| p.session == r.to && p.request.is_some()))
        })
    {
        body = body.child(
            hint(t(
                "Each editor takes one variation at a time. Remaining requests wait.",
            ))
            .key("queue"),
        );
    }
    let action = if n == 0 {
        Button::new(t("Connect an agent"))
            .control_size(ControlSize::Large)
            .variant(ButtonVariant::Contrast)
            .on_press(|s: &mut Ink, tx: &mut Tx| {
                s.ext.requests.variations.connecting = true;
                settings::open(s, Panel::Connect, tx);
            })
            .build(k)
            .key("variation/connect")
    } else {
        Button::new(t("Create variations"))
            .control_size(ControlSize::Large)
            .variant(ButtonVariant::Contrast)
            .disabled(!valid(s, v))
            .on_press(create)
            .build(k)
            .key("variation/create")
    };
    let footer = row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(el().grow(1.))
        .child(
            Button::new(t("Cancel"))
                .control_size(ControlSize::Large)
                .on_press(settings::close)
                .build(k),
        )
        .child(action);
    (body, footer)
}
