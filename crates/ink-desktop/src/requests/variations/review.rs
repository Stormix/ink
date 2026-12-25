use super::*;
use crate::{compare, link};
use rune::SurfaceFit;
use rune_kit::ControlSize;

pub(super) struct Review {
    set: String,
    selected: usize,
    pub(super) discard: Option<(String, u64)>,
    revision: Option<u64>,
    busy: bool,
    previews: Vec<Option<compare::Preview>>,
}

fn members<'a>(s: &'a Ink, set: &str) -> Vec<(&'a Comment, &'a Variation)> {
    let mut list: Vec<_> = s
        .full()
        .comments
        .iter()
        .filter_map(|c| {
            let v = c.variation.as_ref()?;
            (v.set == set).then_some((c, v))
        })
        .collect();
    list.sort_by_key(|(_, v)| v.order);
    list
}

fn author_color(s: &Ink, c: &Comment) -> Color {
    if let Some(p) = holder(s, c) {
        s.colors.color(&p.session)
    } else if let Some(reply) = c.replies.last() {
        s.colors.color(&reply.session)
    } else {
        kit().c.text_faint
    }
}

fn summary(s: &Ink, c: &Comment) -> String {
    if c.node_id
        .as_ref()
        .is_none_or(|id| !s.full().nodes.contains_key(id))
    {
        return t("The layer was deleted").into();
    }
    if c.resolved {
        return t("Kept").into();
    }
    if c.variation.as_ref().is_some_and(|v| v.stopped) {
        return t("Stopped").into();
    }
    if let Some(p) = holder(s, c) {
        return tf("Working · {0}", &[&p.name]);
    }
    if let Some(reply) = c.replies.last() {
        return tf("Ready · {0}", &[&reply.author]);
    }
    status(s, c).1
}

pub(crate) fn group(s: &Ink, set: &str) -> El {
    let k = &*kit();
    let list = members(s, set);
    let source = &list[0].1.source;
    let name = s
        .full()
        .nodes
        .get(source)
        .map_or(t("Original missing"), |n| n.name.as_str());
    let open = list.iter().filter(|(c, _)| !c.resolved).count();
    let done = list
        .iter()
        .filter(|(c, _)| !c.resolved && !c.replies.is_empty())
        .count();
    let mut group = col()
        .w_full()
        .gap(10.)
        .padding(14.)
        .key(format!("set/{set}"))
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(
            text(name)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate(),
        )
        .child(hint(tf(
            "{0} of {1} ready",
            &[&done.to_string(), &open.to_string()],
        )));
    for (c, v) in list.into_iter().filter(|(c, _)| !c.resolved) {
        let id = c.id.clone();
        let card = col()
            .w_full()
            .gap(4.)
            .padding(6.)
            .radius(k.radius.sm)
            .key(format!("version/{id}"))
            .role("button")
            .label(v.direction.as_str())
            .child(
                text(v.direction.as_str())
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .truncate(),
            )
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(6.)
                    .child(dot(author_color(s, c), 6.))
                    .child(hint(summary(s, c)).min_w(0.).grow(1.)),
            );
        group = group.child(
            k.interactive(card)
                .keyboard_focus_only()
                .press_on_return()
                .on_press(move |s: &mut Ink| panel::open_pin(s, &id)),
        );
        if c.pending_request()
            && holder(s, c).is_none()
            && c.node_id
                .as_ref()
                .is_some_and(|id| s.full().nodes.contains_key(id))
        {
            let prompt = format!(
                "In Ink document {}, take request {} with set_presence. Read its brief with list_comments. Edit only frame {}. Prefix each edit and reply request_id with the returned request_id_prefix. Capture the result, then reply on that pin.",
                s.full().id,
                c.id,
                c.node_id.as_deref().unwrap_or_default()
            );
            group = group.child(
                row().child(
                    Button::new(t("Copy prompt"))
                        .control_size(ControlSize::Small)
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut Ink, tx: &mut Tx| {
                            tx.copy(prompt.clone());
                            s.say(t("Prompt copied"), "");
                        })
                        .build(k)
                        .key(format!("prompt/{}", c.id)),
                ),
            );
        }
    }
    let set = set.to_owned();
    group.child(
        Button::new(t("View variations"))
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                if !s.finish_drafts() {
                    return;
                }
                let Some((_, v)) = members(s, &set).first().copied() else {
                    return;
                };
                let review = Review {
                    set: set.clone(),
                    selected: 0,
                    discard: None,
                    revision: None,
                    busy: false,
                    previews: vec![],
                };
                s.ext.requests.variations = State {
                    tab: s.tab_id,
                    source: v.source.clone(),
                    review: Some(review),
                    ..Default::default()
                };
                settings::open(s, Panel::Variations, tx);
            })
            .build(k)
            .w_full()
            .key("variation/view"),
    )
}

pub fn poll(s: &mut Ink) -> bool {
    if settings::showing(s) != Some(Panel::Variations) {
        return false;
    }
    let state = &s.ext.requests.variations;
    if state.tab != s.tab_id {
        settings::close(s);
        return true;
    }
    let Some(review) = &state.review else {
        return false;
    };
    let rev = s.revision();
    let list = members(s, &review.set);
    if list.iter().all(|(c, _)| c.resolved) {
        settings::close(s);
        return true;
    }
    if review.busy || review.revision == Some(rev) {
        return false;
    }
    let set = review.set.clone();
    let document = s.expanded_document.clone();
    let snap = s.owner.snapshot();
    if snap.document.revision != rev {
        return false;
    }
    let frames: Vec<_> = std::iter::once(state.source.clone())
        .chain(list.iter().filter_map(|(c, _)| c.node_id.clone()))
        .map(|id| {
            snap.scene
                .get(&id)
                .map(|item| (id, item.local.width, item.local.height))
        })
        .collect();
    s.ext.requests.variations.review.as_mut().unwrap().busy = true;
    s.link.run(
        move || {
            link::guard(|| {
                Ok(frames
                    .into_iter()
                    .map(|frame| {
                        let (id, w, h) = frame?;
                        compare::authored(&document, &id, w, h).ok()
                    })
                    .collect::<Vec<_>>())
            })
        },
        move |s, result, _| {
            let current = s.revision() == rev;
            if let Some(view) = &mut s.ext.requests.variations.review
                && view.set == set
            {
                view.busy = false;
                if current {
                    view.previews = result.unwrap_or_default();
                    view.revision = Some(rev);
                }
            }
        },
    );
    true
}

pub(super) fn comparison(s: &Ink, view: &Review) -> El {
    let k = &*kit();
    let list = members(s, &view.set);
    let mut body = col().w_full().gap(14.);
    if list.is_empty() {
        return body;
    }
    let width = (s.view.size[0] - 32.).min(1240.) - 32.;
    let narrow = width < (list.len() + 1) as f32 * 258.;
    let selected = view.selected.min(list.len() - 1);
    let mut columns = vec![0];
    if narrow {
        columns.push(selected + 1);
        let mut tabs = row().key("choose-version").gap(6.);
        for (i, _) in list.iter().enumerate() {
            tabs = tabs.child(
                Button::new((i + 1).to_string())
                    .variant(if selected == i {
                        ButtonVariant::Contrast
                    } else {
                        ButtonVariant::Neutral
                    })
                    .on_press(move |s: &mut Ink| {
                        if let Some(v) = &mut s.ext.requests.variations.review {
                            v.selected = i;
                            v.discard = None;
                        }
                    })
                    .build(k)
                    .key(format!("choose/{i}")),
            );
        }
        body = body.child(tabs);
    } else {
        columns.extend(1..=list.len());
    }
    let w = (width + 12.) / columns.len() as f32 - 12.;
    let h = (s.view.size[1] - if narrow { 410. } else { 368. }).clamp(150., 600.);
    let scale = view
        .previews
        .iter()
        .flatten()
        .map(|p| ((w - 12.) / p.width).min((h - 12.) / p.height))
        .fold(1_f32, f32::min);
    let mut strip = row().key("versions").w_full().gap(12.).items_start();
    for index in columns {
        let target = index.checked_sub(1).map(|i| list[i]);
        let id = target.map_or_else(
            || s.ext.requests.variations.source.clone(),
            |(c, _)| c.node_id.clone().unwrap_or_default(),
        );
        let title = target.map_or(t("Current original"), |(_, v)| v.direction.as_str());
        let node = s.full().nodes.get(&id);
        let caption = target.map_or_else(
            || node.map_or(t("Original missing").into(), |n| n.name.clone()),
            |(c, _)| summary(s, c),
        );
        let preview = match view.previews.get(index).and_then(Option::as_ref) {
            Some(p) if node.is_some() => el()
                .size(p.width * scale, p.height * scale)
                .pixels_fit(&p.pixels, SurfaceFit::Stretch)
                .role("img")
                .label(title),
            _ if view.busy => hint(t("Loading…")),
            _ if node.is_none() => hint(t("The layer was deleted")),
            _ => hint(t("Preview unavailable")),
        };
        let mut column = col()
            .w(w)
            .gap(8.)
            .key(format!("variation/{index}"))
            .child(
                text(title)
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .truncate()
                    .help_when_truncated(title),
            )
            .child(
                row()
                    .gap(6.)
                    .items_center()
                    .children(target.map(|(c, _)| dot(author_color(s, c), 6.)))
                    .child(
                        text(caption)
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .min_w(0.)
                            .grow(1.)
                            .truncate(),
                    ),
            )
            .child(
                col()
                    .w(w)
                    .h(h)
                    .center()
                    .fill(ink().canvas)
                    .radius(k.radius.md)
                    .child(preview),
            )
            .child(
                Button::new(t("Edit on canvas"))
                    .disabled(node.is_none())
                    .on_press(move |s: &mut Ink| {
                        settings::close(s);
                        s.reveal_layer(&id);
                    })
                    .build(k)
                    .key("edit")
                    .w_full(),
            );
        if let Some((c, _)) = target
            && !c.resolved
        {
            column = column.child(actions(s, c, view));
            if let Some(reply) = c.replies.last() {
                column = column.child(hint(reply.text.clone()));
            }
        }
        strip = strip.child(column);
    }
    body.child(strip)
}

fn actions(s: &Ink, c: &Comment, view: &Review) -> El {
    let k = &*kit();
    let id = c.id.clone();
    let mut out = col().key("actions").w_full().gap(6.);
    if holder(s, c).is_some() {
        return out.child(
            Button::new(t("Stop request"))
                .on_press(move |s: &mut Ink| stop(s, &id))
                .build(k)
                .key("stop")
                .w_full(),
        );
    }
    let root = c.node_id.as_deref().unwrap_or_default();
    let Some(node) = s.full().nodes.get(root) else {
        return out.child(
            Button::new(t("Resolve"))
                .on_press(move |s: &mut Ink| resolve(s, &id))
                .build(k)
                .key("resolve"),
        );
    };
    if let Some((pending, rev)) = &view.discard
        && pending == &id
    {
        let rev = *rev;
        return out
            .child(
                hint(tf("Discard {0} and all edits to it?", &[&node.name])).key("discard-warning"),
            )
            .child(
                Button::new(t("Discard frame"))
                    .on_press(move |s: &mut Ink| discard(s, &id, rev))
                    .build(k)
                    .key("confirm")
                    .w_full(),
            )
            .child(
                Button::new(t("Cancel"))
                    .on_press(|s: &mut Ink| {
                        if let Some(v) = &mut s.ext.requests.variations.review {
                            v.discard = None;
                        }
                    })
                    .build(k)
                    .key("cancel")
                    .w_full(),
            );
    }
    let keep = id.clone();
    out = out.child(
        Button::new(t("Keep"))
            .variant(ButtonVariant::Contrast)
            .on_press(move |s: &mut Ink| resolve(s, &keep))
            .build(k)
            .key("keep")
            .w_full(),
    );
    let rev = s.revision();
    out.child(
        Button::new(t("Discard…"))
            .variant(ButtonVariant::Ghost)
            .disabled(!s.full().roots.iter().any(|id| id == root))
            .on_press(move |s: &mut Ink| {
                s.ext.requests.variations.error.clear();
                if let Some(v) = &mut s.ext.requests.variations.review {
                    v.discard = Some((id.clone(), rev));
                }
            })
            .build(k)
            .key("discard")
            .w_full(),
    )
}
