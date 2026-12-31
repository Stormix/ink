use super::*;
use crate::settings::tn;
use crate::wet::Pours;

pub(super) fn queue(
    s: &Ink,
    open: &[(&Comment, &Variation)],
    compare: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    let k = &*kit();
    let mut recipients = Vec::new();
    for &(c, _) in open {
        if let Some(to) = c.request_to.as_deref()
            && state(s, c) == "Waiting for pickup"
            && !recipients.contains(&to)
        {
            recipients.push(to);
        }
    }
    let primary = recipients.is_empty() || open.iter().any(|(c, _)| is_ready(s, c));
    let compare = Button::new(t("Compare"))
        .variant(if primary {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Neutral
        })
        .on_press(compare)
        .build(k)
        .key("variation/view")
        .px(6.)
        .h(28.);
    let copy = |to: &str, first| {
        button(s, open, to)
            .variant(if !primary && first {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Neutral
            })
            .build(k)
            .key(format!("handoff/{to}"))
            .px(6.)
            .h(28.)
    };
    let mut rows = col().key("handoffs").w_full().px(6.).py(4.).gap(6.);
    if let [to] = recipients.as_slice() {
        let instruction = if to.is_empty() {
            t("Paste into any editor’s client.").to_owned()
        } else {
            tf("Paste into {0}’s client.", &[recipient_name(s, to)])
        };
        return rows
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(6.)
                    .child(copy(to, true).grow(1.))
                    .child(compare),
            )
            .child(
                text(&instruction)
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate()
                    .help_when_truncated(&instruction),
            );
    }
    for (i, to) in recipients.into_iter().enumerate() {
        let name = recipient_name(s, to);
        rows = rows.child(
            row()
                .w_full()
                .items_center()
                .gap(8.)
                .child(
                    text(name)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .min_w(0.)
                        .grow(1.)
                        .truncate()
                        .help_when_truncated(name),
                )
                .child(copy(to, i == 0)),
        );
    }
    rows.child(compare.w_full())
}

pub(super) fn instruction(s: &Ink, c: &Comment) -> String {
    let to = c.request_to.as_deref().unwrap_or_default();
    if to.is_empty() {
        t("Paste the handoff into any editor’s client.").into()
    } else if state(s, c) == "Unavailable" {
        tf(
            "{0} is unavailable. Reassign this copy.",
            &[recipient_name(s, to)],
        )
    } else {
        tf(
            "Paste the handoff into {0}’s client.",
            &[recipient_name(s, to)],
        )
    }
}

pub(super) fn primary(s: &Ink, c: &Comment, v: &Variation) -> Option<El> {
    if state(s, c) != "Waiting for pickup" {
        return None;
    }
    Some(
        button(s, &members(s, &v.set), c.request_to.as_deref()?)
            .variant(ButtonVariant::Contrast)
            .build(&kit())
            .key("copy-handoff"),
    )
}

fn button(s: &Ink, list: &[(&Comment, &Variation)], to: &str) -> Button {
    let requests: Vec<_> = list
        .iter()
        .filter_map(|(c, _)| {
            (c.request_to.as_deref() == Some(to) && state(s, c) == "Waiting for pickup")
                .then_some((&c.id, c.page(s.full()), &c.node_id))
        })
        .collect();
    let label = tn(requests.len(), "Copy handoff", "Copy handoff ({0})");
    let round = round_label(s, &list[0].1.set);
    let prompt = format!(
        "In Ink document {:?}, work through only these variations from {round} in order, one at a time (request ID, page ID, frame ID): {}. \
         For each, read its brief with list_comments(comment_id=ID, available=true). Skip unavailable requests. \
         Claim it with set_presence(request=ID) before editing. Only on success, edit just the listed copy and its children. \
         Use that claim’s request_id_prefix plus a fresh suffix for each edit and reply. \
         Check with capture, then reply on that pin with comment(action=reply, comment_id=ID) before taking the next request.",
        s.full().id,
        json!(requests)
    );
    Button::new(label).on_press(move |s: &mut Ink, tx: &mut Tx| {
        tx.copy(prompt.clone());
        s.say(
            t("Handoff copied"),
            t("Paste it into the agent’s client to request pickup."),
        );
    })
}

pub(super) fn reassign_menu(s: &Ink, c: &Comment, view: &Review, popups: &mut Vec<El>) -> El {
    let id = c.id.clone();
    let current = c.request_to.as_deref().unwrap_or_default();
    let mut options = vec![SelectOption::new("", t("Any editor"))];
    let mut reviewers = Vec::new();
    for (session, label, grant) in recipients(s, current) {
        options.push(SelectOption::new(session, label));
        if grant {
            reviewers.push(session.to_owned());
        }
    }
    let disabled = current.is_empty() && options.len() == 1;
    Select::options("reassign", options)
        .label(t("Reassign"))
        .current(Some(current))
        .current_label(Some(t("Reassign")))
        .disabled(disabled)
        .step_closed(false)
        .menu_min_width(328.)
        .press_on_return(true)
        .open_state(&view.recipient, |s: &mut Ink| {
            &mut s.ext.requests.variations.review.as_mut().unwrap().recipient
        })
        .on_choose(move |s: &mut Ink, to, _| {
            reassign_waiting(s, &id, to, reviewers.iter().any(|session| session == to));
        })
        .pour(&kit(), popups)
}

pub(crate) fn keep_waiting(s: &mut Ink, id: &str) {
    if update_waiting(s, id, None) && s.pins.card.as_deref() == Some(id) {
        dismiss_pin(s);
    }
}

pub(crate) fn reassign_waiting(s: &mut Ink, id: &str, to: &str, grant: bool) {
    if !to.is_empty()
        && !recipients(s, "")
            .any(|(session, _, needs_access)| session == to && grant == needs_access)
    {
        s.say(t("Agent access changed"), t("Choose a recipient again."));
        return;
    }
    if update_waiting(s, id, Some(to)) && grant {
        allow_copy(s, to, id);
    }
}

fn update_waiting(s: &mut Ink, id: &str, recipient: Option<&str>) -> bool {
    if !s.finish_drafts() {
        return false;
    }
    let mut comments = s.full().comments.clone();
    let Some(c) = comments
        .iter_mut()
        .find(|c| c.id == id && c.variation.is_some() && c.pending_request())
    else {
        return false;
    };
    if holder(s, c).is_some()
        || !c
            .node_id
            .as_ref()
            .is_some_and(|id| s.full().nodes.contains_key(id))
    {
        return false;
    }
    let page = c.page(s.full()).to_owned();
    let label = if let Some(to) = recipient {
        if c.request_to.as_deref() == Some(to) {
            return false;
        }
        c.request_to = Some(to.into());
        "Reassign variation"
    } else {
        c.resolved = true;
        "Stop waiting and keep copy"
    };
    c.updated_at = now();
    let batch = Batch {
        author: HUMAN.into(),
        request_id: new_id("variation"),
        base_revision: s.revision(),
        label: label.into(),
        commands: vec![Command::SetDocument {
            patch: patch([("comments", json!(comments))]),
        }],
    };
    let changed = s.apply_current(&page, batch, Some(id));
    if s.ext.requests.variations.review.is_some() {
        s.ext.requests.variations.error = if changed {
            String::new()
        } else {
            t("The design or assignment changed. Review it and try again.").into()
        };
    }
    changed
}
