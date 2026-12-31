//! Canvas comments are copied into an editable draft only on request.
use std::{borrow::Cow, fmt::Write};

use crate::widgets::Button;
use ink_model::Comment;
use rune::{El, GrowthSpec, Key, ScrollSpec, Tx, col, row, text};
use rune_kit::{ButtonVariant, ControlSize, Placement, Popover};

use crate::{
    overlay::number,
    requests,
    settings::{t, tf},
    state::Ink,
    theme::kit,
};

const ROW: f32 = 48.;

fn location(s: &Ink, c: &Comment, ids: bool) -> String {
    let doc = s.full();
    let page = c.page(doc);
    let label = |id: &str, name: Option<&str>| match name.filter(|n| !n.trim().is_empty()) {
        Some(name) if ids && name != id => format!("{name:?} ({id})"),
        Some(name) => name.to_owned(),
        None => id.to_owned(),
    };
    let page = label(
        page,
        doc.pages
            .iter()
            .find(|p| p.id == page)
            .map(|p| p.name.as_str()),
    );
    let x = number(c.position.x);
    let y = number(c.position.y);
    if let Some(id) = &c.node_id {
        let node = s.committed().node(id).or_else(|| doc.nodes.get(id));
        let layer = label(id, node.map(|n| n.name.as_str()));
        if ids {
            format!("{page}, {layer}, layer position ({x}, {y})")
        } else {
            format!("{page}, {layer}")
        }
    } else if ids {
        format!("{page}, page position ({x}, {y})")
    } else {
        format!("{page} ({x}, {y})")
    }
}

pub(crate) fn share_comment(s: &mut Ink, id: &str, tx: &mut Tx) {
    stage(s, Some(id), tx);
}

fn stage(s: &mut Ink, id: Option<&str>, tx: &mut Tx) {
    if s.at_home || crate::tabs::is_leaving(s) {
        return;
    }
    super::compose(s, tx);
    let active = s.chat.threads.first();
    if active.is_some_and(|thread| thread.dictation.is_some() || thread.draft.is_composing()) {
        s.say(
            t("Finish your message first"),
            t("Finish dictation or text input, then add comments."),
        );
        return;
    }
    if active.is_some_and(|thread| thread.parent.is_some() && !s.chat.can_message(thread)) {
        s.say(
            t("This teammate can’t receive messages yet"),
            t("Choose a chat that can receive messages."),
        );
        return;
    }
    let open = s.full().comments.iter().filter(|c| {
        (c.decision.is_some() && id == Some(&c.id))
            || !c.resolved
                && match id {
                    Some(id) => id == c.id && (requests::local(c) || c.is_direction()),
                    None => requests::local(c),
                }
    });
    let count = open.clone().count();
    if count == 0 {
        return;
    }
    let mut block = if let Some(d) = open.clone().next().and_then(|c| c.decision.as_ref()) {
        t(if d.guidance {
            "Agent guidance"
        } else {
            "Past decision for context only"
        })
        .to_owned()
    } else if id.is_some() && open.clone().all(Comment::is_direction) {
        t("The direction of this design").to_owned()
    } else if id.is_some() {
        t("1 canvas comment").to_owned()
    } else {
        tf(
            "All open canvas comments on all pages ({0})",
            &[&count.to_string()],
        )
    };
    for c in open {
        writeln!(block, "\n{}\n{}", location(s, c, true), c.text).unwrap();
        if let Some(d) = &c.decision {
            writeln!(block, "{}", d.rationale).unwrap();
        }
    }
    requests::dismiss_pin(s);
    if let Some(thread) = s.chat.threads.first_mut() {
        insert(thread, &block);
        tx.focus(super::COMPOSER, false);
    } else {
        // On first open, provider discovery can finish after the canvas click.
        s.chat.stage_text(&block);
    }
}

pub(super) fn insert(thread: &mut super::Thread, block: &str) {
    thread.draft.undo_group(|edit| {
        let end = edit.text.len();
        edit.set_selection(end, end);
        if end > 0 {
            edit.insert("\n\n");
        }
        // The final newline keeps @text in the comment out of the layer picker.
        edit.insert(block);
    });
}

pub(super) fn open(s: &mut Ink, tx: &mut Tx) {
    s.chat.dismiss_menus();
    s.chat.comments_open = true;
    tx.focus_when_shown("chat/comments/panel", tx.by_keys());
}

pub(super) fn menu(s: &Ink, layer: &mut Vec<El>) {
    if !s.chat.comments_open {
        return;
    }
    let k = &*kit();
    let popup = Popover::new("chat/comments")
        .label(t("Canvas comments"))
        .open(true)
        .anchor_key("chat/composer")
        .placement(Placement::TopStart)
        .gutter(8.)
        .width(super::panel::menu_width(s, 344.))
        .padding(6.)
        .close_on_escape(true)
        .focus_return(false)
        .on_close_tx(close)
        .on_key(|s: &mut Ink, e, tx| {
            match e.key {
                Key::Tab => close(s, tx),
                Key::Backspace | Key::Delete => {}
                _ => return false,
            }
            true
        })
        .child(list(s));
    crate::wet::pour_popover(popup, crate::wet::Spout::Foot, k, layer)
}

fn close(s: &mut Ink, tx: &mut Tx) {
    s.chat.comments_open = false;
    tx.focus(super::COMPOSER, false);
}

fn list(s: &Ink) -> El {
    let k = &*kit();
    let comments = &s.full().comments;
    let (open, resolved): (Vec<_>, Vec<_>) = (0..comments.len())
        .rev()
        .filter(|&i| requests::local(&comments[i]))
        .partition(|&i| !comments[i].resolved);
    let count = open.len();
    let mut header = row()
        .w_full()
        .h(34.)
        .px(8.)
        .items_center()
        .child(text(t("Canvas comments")).font(k.ty.ui_medium).grow(1.));
    if count > 0 {
        header = header.child(
            Button::new(tf("Add all open ({0})", &[&count.to_string()]))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut Ink, tx: &mut Tx| stage(s, None, tx))
                .build(k)
                .key("chat/comments/all")
                .help(t("Add all open comments on every page to this draft")),
        );
    }
    let mut panel = col()
        .key("chat/comments/panel")
        .focus_group()
        .w_full()
        .child(header);
    if open.is_empty() && resolved.is_empty() {
        return panel.child(
            text(t(
                "Use Comment in the toolbar to leave a note on the canvas.",
            ))
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .px(8.)
            .py(8.)
            .wrap_anywhere(),
        );
    }
    if count > 0 {
        panel = panel.child(
            text(t("All pages. Review the draft before sending."))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .px(8.)
                .pb(6.),
        );
    }
    let mut list = col()
        .key("chat/comments/list")
        .w_full()
        .scroll(ScrollSpec::default());
    let mut height = 0.;
    for (title, indices) in [("Open", open), ("Resolved", resolved)] {
        if indices.is_empty() {
            continue;
        }
        let doc = s.full().clone();
        height += 28. + ROW * indices.len() as f32;
        list = list
            .child(
                row().h(28.).items_center().px(8.).child(
                    text(format!("{} ({})", t(title), indices.len()))
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                ),
            )
            .child(col().w_full().growth(GrowthSpec::default()).virtual_rows(
                indices.len(),
                ROW,
                move |_: &Ink, i| Cow::Owned(format!("chat/comments/{title}/{i}")),
                move |s: &Ink, i| item(s, &doc.comments[indices[i]]),
            ));
    }
    panel.child(k.scroll_bar(list.h(height.min((s.view.size[1] - 160.).clamp(96., 288.)))))
}

fn item(s: &Ink, c: &Comment) -> El {
    let k = &*kit();
    let id = c.id.clone();
    let detail = location(s, c, false);
    let visit = k
        .interactive(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .px(8.)
                .py(6.)
                .gap(2.)
                .radius(k.radius.sm),
        )
        .key(format!("chat/comments/visit/{id}"))
        .role("button")
        .focusable(true)
        .press_on_return()
        .keyboard_focus_only()
        .label(tf("Go to comment: {0}, {1}", &[&c.text, &detail]))
        .help(t("Go to comment"))
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            s.chat.comments_open = false;
            requests::visit(s, &id, tx);
        })
        .child(text(c.text.trim()).font(k.ty.ui).truncate())
        .child(
            text(detail)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        );
    let mut entry = row()
        .w_full()
        .h(ROW)
        .items_center()
        .pr(8.)
        .gap(4.)
        .child(visit);
    if !c.resolved {
        let id = c.id.clone();
        entry = entry.child(
            Button::new(t("Add"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut Ink, tx: &mut Tx| share_comment(s, &id, tx))
                .build(k)
                .key(format!("chat/comments/add/{}", c.id))
                .label(tf("Add comment to draft: {0}", &[&c.text]))
                .help(t("Add this comment to the chat draft")),
        );
    }
    entry
}
