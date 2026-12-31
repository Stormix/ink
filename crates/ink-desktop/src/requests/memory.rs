use super::*;
use crate::theme::space;
use ink_model::Decision;
use rune_kit::ControlSize;

#[derive(Default)]
pub(super) struct Memory {
    draft: Option<Draft>,
    what: TextEdit,
    why: TextEdit,
    sources: bool,
}

struct Draft {
    note: Comment,
    new: bool,
}

fn memory(s: &mut Ink) -> &mut Memory {
    &mut s.request_review.get_or_insert_default().memory
}

fn start(s: &mut Ink, tx: &mut Tx, source: Option<&Comment>) {
    if memory(s).draft.is_some() {
        tx.focus_when_shown("memory/what", false);
        return;
    }
    let editing = source.filter(|c| c.decision.is_some());
    let note = editing.cloned().unwrap_or_else(|| Comment {
        id: new_id("decision"),
        author: "User".into(),
        session: HUMAN.into(),
        page_id: source.map_or_else(|| s.page_id.clone(), |c| c.page(s.full()).to_owned()),
        node_id: match source {
            Some(c) => c.node_id.clone(),
            None => match s.selection.as_slice() {
                [id] => Some(id.clone()),
                _ => None,
            },
        },
        resolved: true,
        decision: Some(Decision {
            source: source.map(|c| c.id.clone()),
            ..Default::default()
        }),
        ..Default::default()
    });
    let m = memory(s);
    m.what = TextEdit::new(&note.text);
    m.why = TextEdit::new(&note.decision.as_ref().unwrap().rationale);
    m.sources = false;
    m.draft = Some(Draft {
        note,
        new: editing.is_none(),
    });
    tx.focus_when_shown("memory/what", false);
}

fn cancel(s: &mut Ink, tx: &mut Tx) {
    *memory(s) = Memory::default();
    tx.focus_when_shown("memory/add", tx.by_keys());
}

fn save(s: &mut Ink, tx: &mut Tx) {
    let m = memory(s);
    let Some(draft) = &m.draft else { return };
    let (original, new) = (draft.note.clone(), draft.new);
    let mut note = original.clone();
    note.text = m.what.text.trim().to_owned();
    let d = note.decision.as_mut().unwrap();
    d.rationale = m.why.text.trim().to_owned();
    d.guidance = false;
    note.updated_at = now();
    if new {
        note.created_at = note.updated_at;
    }
    if let Err(reason) = note.validate() {
        s.fail(t("Check the decision and reason"), reason);
        return;
    }
    if commit(s, "Save design decision", |comments| {
        if new {
            comments.push(note.clone());
        } else {
            *comments.iter_mut().find(|c| **c == original)? = note.clone();
        }
        Some(())
    }) {
        cancel(s, tx);
    } else if s.notice.is_none() {
        s.say(
            t("This decision changed"),
            t("Copy your edits before reopening it."),
        );
    }
}

fn toggle(s: &mut Ink, original: &Comment) {
    commit(s, "Change agent guidance", |comments| {
        let c = comments.iter_mut().find(|c| **c == *original)?;
        let d = c.decision.as_mut()?;
        d.guidance = !d.guidance;
        c.updated_at = now();
        Some(())
    });
}

fn scope(s: &Ink, c: &Comment) -> String {
    if let Some(id) = &c.node_id {
        return s
            .committed()
            .node(id)
            .or_else(|| s.full().nodes.get(id))
            .map_or_else(|| tf("Missing layer {0}", &[id]), |n| n.name.clone());
    }
    s.full()
        .pages
        .iter()
        .find(|p| p.id == c.page_id)
        .map_or_else(|| c.page_id.clone(), |p| p.name.clone())
}

fn secondary(words: impl Into<String>) -> El {
    text(words.into())
        .color(kit().c.text_muted)
        .font(kit().ty.ui)
        .wrap_anywhere()
}

fn button(label: &str) -> Button {
    Button::new(t(label))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
}

fn editor(s: &Ink, m: &Memory, draft: &Draft) -> El {
    let k = &*kit();
    let d = draft.note.decision.as_ref().unwrap();
    let mut out = col()
        .w_full()
        .gap(space::ROW)
        .child(text(scope(s, &draft.note)).font(k.ty.ui_medium).truncate());
    if let Some(source) = s
        .full()
        .comments
        .iter()
        .find(|c| Some(&c.id) == d.source.as_ref())
    {
        out = out.child(secondary(&source.text).max_lines(3));
        if let Some(reply) = source.replies.last() {
            out = out.child(secondary(&reply.text).max_lines(3));
        }
    }
    out.child(secondary(t("Decision")))
        .child(TextArea::new(&m.what).label(t("Decision")).placeholder(t("What did you choose?"))
            .width(None).auto_grow(1, 5).on_edit(|s: &mut Ink| &mut memory(s).what)
            .build(k).key("memory/what"))
        .child(secondary(t("Why")))
        .child(TextArea::new(&m.why).label(t("Why")).placeholder(t("What led to this choice?"))
            .width(None).auto_grow(1, 5).on_edit(|s: &mut Ink| &mut memory(s).why)
            .build(k).key("memory/why"))
        .child(secondary(t(if d.guidance {
            "Saving removes this from agent guidance until you approve it again."
        } else {
            "Anyone with document access can read this. You can approve it for future agents after saving."
        })))
        .child(button("Save decision").variant(ButtonVariant::Contrast)
            .disabled(m.what.text.trim().is_empty() || m.why.text.trim().is_empty())
            .on_press(save).build(k).key("memory/save").w_full())
        .child(button("Cancel").on_press(cancel).build(k).key("memory/cancel").w_full())
}

pub(super) fn from_comment(c: &Comment) -> El {
    let source = c.clone();
    button("Record decision")
        .on_press(move |s: &mut Ink, tx: &mut Tx| start(s, tx, Some(&source)))
        .build(&kit())
        .key(format!("memory/from/{}", c.id))
        .w_full()
}

pub(super) fn panel(s: &Ink) -> El {
    let k = &*kit();
    let m = &s.request_review.as_ref().unwrap().memory;
    let mut out = col()
        .key("design-memory")
        .w_full()
        .padding(space::EDGE)
        .gap(space::ROW)
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .child(
            text(t("Design memory"))
                .font(ink().title)
                .color(k.c.text_base)
                .h(18.),
        );
    if let Some(draft) = &m.draft {
        return out.child(editor(s, m, draft));
    }
    out = out.child(
        button("Record decision")
            .on_press(|s: &mut Ink, tx: &mut Tx| start(s, tx, None))
            .build(k)
            .key("memory/add")
            .w_full()
            .help(t(
                "Select one layer to attach a decision to it, or save it on this page.",
            )),
    );
    let sources: Vec<_> = s
        .full()
        .comments
        .iter()
        .rev()
        .filter(|c| {
            c.decision.is_none() && (c.resolved || c.is_direction() || c.variation.is_some())
        })
        .collect();
    if !sources.is_empty() {
        out = out.child(
            button(if m.sources {
                "Hide feedback"
            } else {
                "From feedback or directions"
            })
            .on_press(|s: &mut Ink| {
                let m = memory(s);
                m.sources = !m.sources;
            })
            .build(k)
            .key("memory/sources")
            .w_full(),
        );
        if m.sources {
            for c in sources {
                out = out
                    .child(secondary(format!("{} · {}", scope(s, c), c.text)).max_lines(3))
                    .child(from_comment(c));
            }
        }
    }
    let mut notes: Vec<_> = s
        .full()
        .comments
        .iter()
        .filter_map(|c| Some((c, c.decision.as_ref()?)))
        .collect();
    notes.sort_by_key(|(c, _)| {
        (
            c.node_id
                .as_ref()
                .is_none_or(|id| !s.selection.contains(id)),
            c.page(s.full()) != s.page_id,
            std::cmp::Reverse(c.updated_at),
        )
    });
    for (c, d) in notes {
        let title = tf(
            if d.guidance {
                "{0} · Agent guidance"
            } else {
                "{0} · Decision"
            },
            &[&scope(s, c)],
        );
        let original = c.clone();
        let edit = c.clone();
        let id = c.id.clone();
        let mut section = col()
            .key(format!("memory/{}", c.id))
            .w_full()
            .pt(space::ROW)
            .gap(space::ROW)
            .child(
                text(title)
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .wrap_anywhere(),
            )
            .child(
                text(c.text.clone())
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .wrap_anywhere()
                    .selectable(true),
            )
            .child(secondary(&d.rationale).selectable(true));
        if let Some(source) = s
            .full()
            .comments
            .iter()
            .find(|source| Some(&source.id) == d.source.as_ref())
        {
            section = section.child(secondary(tf("From {0}", &[&source.text])).max_lines(2));
        }
        out = out.child(
            section
                .child(
                    button(if d.guidance {
                        "Stop using as guidance"
                    } else {
                        "Use as agent guidance"
                    })
                    .disabled(
                        !d.guidance
                            && c.node_id
                                .as_ref()
                                .is_some_and(|id| !s.full().nodes.contains_key(id)),
                    )
                    .on_press(move |s: &mut Ink| toggle(s, &original))
                    .build(k)
                    .key(format!("memory/approve/{}", c.id))
                    .w_full(),
                )
                .child(
                    row()
                        .w_full()
                        .gap(space::ROW)
                        .flex_wrap()
                        .child(
                            button("Edit decision")
                                .on_press(move |s: &mut Ink, tx: &mut Tx| start(s, tx, Some(&edit)))
                                .build(k)
                                .key(format!("memory/edit/{}", c.id))
                                .grow(1.),
                        )
                        .child(
                            button("Add to chat")
                                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                                    crate::chat::share_comment(s, &id, tx)
                                })
                                .build(k)
                                .key(format!("memory/chat/{}", c.id))
                                .grow(1.),
                        ),
                ),
        );
    }
    out
}
