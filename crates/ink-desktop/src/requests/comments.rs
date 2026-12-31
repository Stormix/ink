//! A comment belongs to the design. Adding it to a chat is a separate action.

use super::*;
use crate::state::Tool;

pub(super) const SIZE: f32 = 24.;
const FIELD: &str = "comment/text";

#[derive(Default)]
pub struct Pins {
    pub(super) card: Option<String>,
    draft: Option<Draft>,
    edit: TextEdit,
}

struct Draft {
    original: Comment,
    new: bool,
}

impl Pins {
    pub(super) fn draft(&self) -> Option<&Comment> {
        self.draft.as_ref().map(|d| &d.original)
    }

    fn editing(&self, id: &str) -> bool {
        self.draft().is_some_and(|c| c.id == id)
    }

    pub(super) fn dismiss(&mut self) {
        self.card = None;
        if self
            .draft()
            .is_some_and(|c| self.edit.text.trim() == c.text)
        {
            *self = Self::default();
        }
    }

    pub(crate) fn update(&mut self, document: &ink_model::Document) {
        if let Some(draft) = &mut self.draft {
            let page = draft.original.page(document);
            if document.has_page(page) {
                draft.original.page_id = page.to_owned();
            }
        }
        if self
            .card
            .as_deref()
            .is_some_and(|id| !self.editing(id) && !document.comments.iter().any(|c| c.id == id))
        {
            self.card = None;
        }
    }
}

pub fn local(c: &Comment) -> bool {
    c.session == HUMAN && c.request_to.is_none() && c.variation.is_none() && c.decision.is_none()
}

pub fn commenting(s: &Ink) -> bool {
    s.ext.requests.placing
}

pub(super) fn toggle(s: &mut Ink, tx: &mut Tx) {
    if commenting(s) {
        dismiss_pin(s);
        return;
    }
    if !s.finish_drafts() {
        return;
    }
    s.ext.requests.directions.close();
    canvas::set_tool(s, Tool::Select);
    s.editing = None;
    tx.blur();
    if let Some(c) = s.pins.draft() {
        if !s.full().has_page(c.page(s.full())) {
            s.ext.requests.placing = true;
            s.say(
                t("Page deleted"),
                t("Click to place your draft on this page."),
            );
            return;
        }
        let id = c.id.clone();
        visit(s, &id, tx);
    } else {
        s.ext.requests.placing = true;
    }
}

pub fn place(s: &mut Ink, at: [f32; 2], node_id: Option<String>, tx: &mut Tx) {
    if !commenting(s) {
        return;
    }
    let world = s.view.to_world(at);
    let position = node_id
        .as_deref()
        .map_or(world, |id| s.shown().world(id).inverse().apply(world));
    let comment = Comment {
        id: new_id("comment"),
        page_id: s.page_id.clone(),
        node_id,
        position,
        author: "User".into(),
        session: HUMAN.into(),
        ..Comment::default()
    };
    s.ext.requests.placing = false;
    s.hover = canvas::Hover::default();
    edit(s, comment, true, tx);
}

pub(super) fn edit(s: &mut Ink, original: Comment, new: bool, tx: &mut Tx) {
    if s.pins.draft.is_none() {
        s.pins.edit = TextEdit::new(&original.text);
    } else if !new {
        s.say(
            t("Unfinished comment"),
            t("Save or cancel this comment before editing another."),
        );
        toggle(s, tx);
        return;
    }
    s.pins.card = Some(original.id.clone());
    s.pins.draft = Some(Draft { original, new });
    tx.focus(FIELD, false);
}

pub(super) fn cancel(s: &mut Ink, tx: &mut Tx) {
    if let Some(draft) = s
        .pins
        .draft
        .take_if(|draft| s.pins.card.as_ref() == Some(&draft.original.id))
    {
        s.pins.edit = TextEdit::default();
        if draft.new {
            s.pins.card = None;
        }
    } else {
        dismiss_pin(s);
    }
    tx.blur();
}

fn save(s: &mut Ink, tx: &mut Tx) {
    let Some(draft) = &s.pins.draft else { return };
    let words = s.pins.edit.text.trim().to_owned();
    if words.is_empty() {
        return;
    }
    let original = draft.original.clone();
    let new = draft.new;
    let label = if new { "Add comment" } else { "Edit comment" };
    let saved = commit(s, label, |comments| {
        if new {
            let mut c = original.clone();
            c.created_at = now();
            c.updated_at = c.created_at;
            c.text.clone_from(&words);
            comments.push(c);
        } else {
            let c = comments
                .iter_mut()
                .find(|c| c.id == original.id && local(c) && c.text == original.text)?;
            c.text.clone_from(&words);
            c.updated_at = now();
        }
        Some(())
    });
    if saved {
        s.pins.draft = None;
        s.pins.edit = TextEdit::default();
        tx.blur();
    } else if s.notice.is_none() {
        s.say(
            t("Comment changed"),
            t("Copy your draft before reopening the latest version."),
        );
    }
}

fn resolution(s: &mut Ink, id: &str, resolved: bool) {
    let label = if resolved {
        "Resolve comment"
    } else {
        "Reopen comment"
    };
    if set_resolved(s, label, id, resolved, local) && resolved {
        dismiss_pin(s);
    }
}

pub fn visit(s: &mut Ink, id: &str, tx: &mut Tx) {
    let Some(c) = s
        .pins
        .draft()
        .into_iter()
        .chain(&s.full().comments)
        .find(|c| c.id == id && local(c))
        .cloned()
    else {
        return;
    };
    let page = c.page(s.full()).to_owned();
    if !s.show_page(&page) {
        return;
    }
    if !s.pins.editing(id) && directions::pinned(s).contains(id) {
        let frame = c.node_id.unwrap_or_default();
        directions::visit(s, &frame, tx);
        return;
    }
    s.ext.requests.placing = false;
    s.ext.requests.directions.close();
    s.pins.card = Some(id.to_owned());
    if let Some(p) = anchor(s, &c) {
        let [left, top, right, bottom] = s.insets();
        let [w, h] = s.view.size;
        let [x, y] = s.view.to_screen(p);
        if x < left || x + SIZE > w - right || y - SIZE < top || y > h - bottom {
            let zoom = s.view.camera.zoom;
            s.set_camera(ink_model::Camera {
                x: p.x - (left - right) / (2. * zoom),
                y: p.y - (top - bottom) / (2. * zoom),
                zoom,
            });
        }
    }
    if s.pins.editing(id) {
        tx.focus(FIELD, false);
    } else {
        tx.blur();
    }
}

pub(super) fn pin(s: &Ink, c: &Comment, [x, y]: [f32; 2]) -> El {
    let k = &*kit();
    let open = s.pins.card.as_ref() == Some(&c.id);
    let draft = s.pins.editing(&c.id);
    let reply = c.replies.last().filter(|r| r.session != HUMAN);
    let fill = if draft || c.resolved || open || reply.is_some() {
        k.c.layer_01
    } else {
        k.c.bg_accent
    };
    let fg = rune_kit::legible_on_all(k.c.submit_fg, &[fill], 4.5);
    let id = c.id.clone();
    let caption = if draft {
        t("Draft comment").to_owned()
    } else if let Some(reply) = reply {
        tf("{0} replied to {1}", &[&reply.author, &c.text])
    } else {
        tf("Comment: {0}", &[&c.text])
    };
    let edge = crate::theme::opposite(fill);
    let mark = if c.resolved {
        icon(&icons::CHECK, 12.).color(fg)
    } else if draft {
        icon(&icons::COMMENT, 16.).color(fg)
    } else if let Some(pair) = reply.and_then(|r| s.colors.assigned(&r.session)) {
        crate::theme::stripe(pair).size(9., 9.)
    } else {
        text((1 + c.replies.len()).to_string())
            .font(k.ty.mono)
            .color(fg)
    };
    let button = k
        .interactive(row())
        .key(format!("comment/pin/{id}"))
        .absolute(x, y)
        .size(SIZE, SIZE)
        .center()
        .fill(fill)
        .outline(if open { 2. } else { 1. }, 0., edge)
        .cursor(rune::Cursor::Default)
        .role("button")
        .label(caption.clone())
        .help(caption)
        .expanded(open)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            if open {
                dismiss_pin(s);
                tx.blur();
            } else {
                visit(s, &id, tx);
            }
        })
        .child(mark);
    k.elevate(button, &k.elevation.floating)
}

pub(super) fn card(s: &Ink, c: &Comment, at: [f32; 2]) -> El {
    let k = &*kit();
    let mut body = col()
        .w_full()
        .px(12.)
        .pt(12.)
        .gap(8.)
        .children(c.node_id.as_deref().map(|node| layer_name(s, node)));
    let mut actions = row().w_full().gap(6.).items_center().justify_end();
    if let Some(draft) = s.pins.draft.as_ref().filter(|d| d.original.id == c.id) {
        let title = if draft.new {
            "New comment"
        } else {
            "Edit comment"
        };
        let field = TextArea::new(&s.pins.edit)
            .label(t("Comment"))
            .placeholder(t("Add a comment…"))
            .width(None)
            .auto_grow(2, 5)
            .on_edit(|s: &mut Ink| &mut s.pins.edit)
            .on_submit(save)
            .on_key(|s: &mut Ink, e, tx| {
                if e.key != Key::Escape {
                    return false;
                }
                cancel(s, tx);
                true
            })
            .build(k)
            .key(FIELD);
        body = body.child(field);
        actions = actions
            .child(
                Button::new(t("Cancel"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(cancel)
                    .build(k)
                    .key("comment/cancel"),
            )
            .child(
                Button::new(t(if draft.new { "Comment" } else { "Save" }))
                    .variant(ButtonVariant::Contrast)
                    .disabled(s.pins.edit.text.trim().is_empty())
                    .on_press(save)
                    .build(k)
                    .key("comment/save"),
            );
        return super::card(s, at, title, (body, actions));
    }
    let title = if c.resolved {
        t("Resolved comment").to_owned()
    } else if c.created_at > 0 {
        tf("You, {0}", &[&crate::tabs_home::ago(c.created_at)])
    } else {
        t("You").to_owned()
    };
    body = body.child(
        text(c.text.clone())
            .font(k.ty.ui)
            .color(k.c.text_base)
            .wrap_anywhere()
            .selectable(true),
    );
    for reply in &c.replies {
        body = body
            .child(
                text(reply.author.clone())
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted)
                    .truncate(),
            )
            .child(
                text(reply.text.clone())
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .wrap_anywhere(),
            );
    }
    let id = c.id.clone();
    let resolved = c.resolved;
    actions = actions.child(
        Button::new(t(if resolved { "Reopen" } else { "Resolve" }))
            .variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut Ink| resolution(s, &id, !resolved))
            .build(k)
            .key("comment/resolve"),
    );
    if !resolved {
        let original = c.clone();
        let id = c.id.clone();
        actions = actions
            .child(
                Button::new(t("Edit"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut Ink, tx: &mut Tx| edit(s, original.clone(), false, tx))
                    .build(k)
                    .key("comment/edit"),
            )
            .child(
                Button::new(t("Add to chat"))
                    .on_press(move |s: &mut Ink, tx: &mut Tx| {
                        crate::chat::share_comment(s, &id, tx)
                    })
                    .build(k)
                    .key("comment/share")
                    .help(t("Review this comment in chat before sending")),
            );
    }
    super::card(s, at, &title, (body, actions))
}
