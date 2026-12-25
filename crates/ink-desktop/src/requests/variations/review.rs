use super::*;
use crate::{compare, link, widgets::text_action};
use rune::SurfaceFit;

#[derive(Default)]
pub(super) struct Review {
    set: String,
    selected: String,
    original: bool,
    picker: SelectState,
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

fn state(s: &Ink, c: &Comment) -> &'static str {
    if c.node_id
        .as_ref()
        .is_none_or(|id| !s.full().nodes.contains_key(id))
    {
        "Deleted"
    } else if c.resolved {
        "Kept"
    } else if c.variation.as_ref().is_some_and(|v| v.stopped) {
        "Stopped"
    } else if holder(s, c).is_some() {
        "Working"
    } else if !c.pending_request() {
        "Ready"
    } else if c
        .request_to
        .as_deref()
        .is_some_and(|id| !id.is_empty() && !editors(s).any(|p| p.session == id))
    {
        "Unavailable"
    } else {
        "Waiting"
    }
}

fn byline(s: &Ink, c: &Comment, spread: bool) -> El {
    let k = &*kit();
    let (session, name) = if let Some(p) = holder(s, c) {
        (p.session.as_str(), p.name.as_str())
    } else if let Some(reply) = c.replies.last() {
        (reply.session.as_str(), reply.author.as_str())
    } else {
        let id = c.request_to.as_deref().unwrap_or_default();
        (
            id,
            if id.is_empty() {
                t("Any editor")
            } else {
                chrome::name(s, id)
            },
        )
    };
    let status = state(s, c);
    let who = text(name)
        .font(k.ty.small)
        .color(k.c.text_muted)
        .min_w(0.)
        .shrink()
        .truncate()
        .help_when_truncated(name);
    row()
        .h(17.)
        .items_center()
        .gap(8.)
        .min_w(0.)
        .children((!session.is_empty()).then(|| avatar(s, session, name).key("avatar")))
        .child(if spread { who.grow(1.) } else { who })
        .child(
            text(t(status))
                .font(k.ty.small_medium)
                .color(if status == "Ready" {
                    ink().live
                } else {
                    k.c.text_muted
                }),
        )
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
    let open: Vec<_> = list.into_iter().filter(|(c, _)| !c.resolved).collect();
    let done = open.iter().filter(|(c, _)| state(s, c) == "Ready").count();
    let mut group = col()
        .w_full()
        .gap(6.)
        .px(11.)
        .pb(16.)
        .key(format!("set/{set}"))
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(
            row()
                .w_full()
                .items_center()
                .px(6.)
                .gap(6.)
                .child(icon(&icons::FRAME, 14.).color(k.c.icon_muted))
                .child(
                    text(name)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .grow(1.)
                        .min_w(0.)
                        .truncate()
                        .help_when_truncated(name),
                )
                .child(hint(tf(
                    "{0} of {1} ready",
                    &[&done.to_string(), &open.len().to_string()],
                ))),
        );
    for (c, v) in open {
        let id = c.id.clone();
        let set = set.to_owned();
        let version = col()
            .grow(1.)
            .min_w(0.)
            .gap(4.)
            .px(6.)
            .py(5.)
            .radius(k.radius.sm)
            .key(format!("version/{id}"))
            .role("button")
            .label(v.direction.as_str())
            .child(
                text(v.direction.as_str())
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .truncate()
                    .help_when_truncated(&v.direction),
            )
            .child(byline(s, c, true));
        let thread = id.clone();
        let mut request = col().key(format!("request/{id}")).w_full().child(
            row()
                .w_full()
                .items_center()
                .gap(4.)
                .child(
                    k.interactive(keyboard_control(version))
                        .keyboard_focus_only()
                        .on_press(move |s: &mut Ink, tx: &mut Tx| {
                            open_review(s, &set, Some(&id), tx)
                        }),
                )
                .child(
                    keyboard_control(mini(
                        format!("thread/{thread}"),
                        &icons::MESSAGE,
                        "View request",
                        move |s, _| panel::open_pin(s, &thread),
                    ))
                    .mr(6.),
                ),
        );
        if c.pending_request() && holder(s, c).is_none() && state(s, c) != "Deleted" {
            let prompt = format!(
                "In Ink document {}, take request {} with set_presence. Read its brief with list_comments. Edit only frame {}. Prefix each edit and reply request_id with the returned request_id_prefix. Capture the result, then reply on that pin.",
                s.full().id,
                c.id,
                c.node_id.as_deref().unwrap_or_default()
            );
            request = request.mb(6.).child(
                row().px(6.).child(text_action(
                    Button::new(t("Copy prompt"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut Ink, tx: &mut Tx| {
                            tx.copy(prompt.clone());
                            s.say(t("Prompt copied"), "");
                        })
                        .build(k)
                        .key(format!("prompt/{}", c.id)),
                )),
            );
        }
        group = group.child(request);
    }
    let set = set.to_owned();
    group.child(
        row().px(6.).pt(6.).child(
            Button::new(t("View variations"))
                .on_press(move |s: &mut Ink, tx: &mut Tx| open_review(s, &set, None, tx))
                .build(k)
                .h(34.)
                .w_full()
                .key("variation/view"),
        ),
    )
}

fn open_review(s: &mut Ink, set: &str, selected: Option<&str>, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let list = members(s, set);
    let Some((c, v)) = list
        .into_iter()
        .filter(|(c, _)| !c.resolved)
        .min_by_key(|(c, _)| (Some(&*c.id) != selected, state(s, c) != "Ready"))
    else {
        return;
    };
    s.ext.requests.variations = State {
        tab: s.tab_id,
        source: v.source.clone(),
        review: Some(Review {
            set: set.to_owned(),
            selected: c.id.clone(),
            ..Default::default()
        }),
        ..Default::default()
    };
    settings::open(s, Panel::Variations, tx);
}

fn select(s: &mut Ink, id: Option<&str>) {
    let state = &mut s.ext.requests.variations;
    state.error.clear();
    if let Some(v) = &mut state.review {
        v.original = id.is_none();
        if let Some(id) = id {
            v.selected = id.to_owned();
        }
        v.discard = None;
    }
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
    let frames: Vec<_> = std::iter::once(Some(state.source.clone()))
        .chain(list.iter().map(|(c, _)| c.node_id.clone()))
        .map(|id| {
            let id = id?;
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

pub(super) fn comparison(s: &Ink, view: &Review, popups: &mut Vec<El>) -> (El, El) {
    let k = &*kit();
    let list = members(s, &view.set);
    let Some(selected) = list
        .iter()
        .position(|(c, _)| c.id == view.selected)
        .or_else(|| list.iter().position(|(c, _)| !c.resolved))
    else {
        return (el(), el());
    };
    let width = (s.view.size[0] - 32.).min(1240.) - 32.;
    let visible: Vec<_> = (0..list.len())
        .filter(|&i| {
            let c = list[i].0;
            !c.resolved || state(s, c) != "Deleted"
        })
        .collect();
    let narrow = width < (visible.len() + 1) as f32 * 236.;
    let mut columns = vec![0];
    if narrow {
        columns.push(selected + 1);
    } else {
        columns.extend(visible.iter().map(|i| i + 1));
    }
    let w = (width + 16.) / columns.len() as f32 - 16.;
    let limit = (s.view.size[1] - 254.).clamp(120., 650.);
    let scale = visible
        .iter()
        .map(|i| i + 1)
        .chain([0])
        .filter_map(|i| view.previews.get(i)?.as_ref())
        .map(|p| ((w - 12.) / p.width).min((limit - 12.) / p.height))
        .fold(1_f32, f32::min);
    let h = view
        .previews
        .iter()
        .flatten()
        .map(|p| p.height * scale + 12.)
        .fold(180_f32, f32::max)
        .min(limit);
    let mut strip = row()
        .role("radiogroup")
        .label(t("Compare variations"))
        .key("versions")
        .w_full()
        .gap(16.)
        .px(16.)
        .py(12.)
        .fill(ink().canvas);
    for index in columns {
        let target = index.checked_sub(1).map(|i| list[i]);
        let id = target.map_or(s.ext.requests.variations.source.as_str(), |(c, _)| {
            c.node_id.as_deref().unwrap_or_default()
        });
        let title = target.map_or(t("Original"), |(_, v)| v.direction.as_str());
        let node = s.full().nodes.get(id);
        let active = if view.original {
            index == 0
        } else {
            index == selected + 1
        };
        let preview = match view.previews.get(index).and_then(Option::as_ref) {
            Some(p) if node.is_some() => el()
                .size(p.width * scale, p.height * scale)
                .pixels_fit(&p.pixels, SurfaceFit::Stretch)
                .role("img")
                .label(title),
            _ if node.is_none() => hint(t("The layer was deleted")),
            _ if view.busy => hint(t("Loading…")),
            _ => hint(t("Preview unavailable")),
        };
        let header = if narrow && index != 0 {
            let options = visible.iter().map(|&i| {
                let (c, v) = list[i];
                SelectOption::new(&c.id, format!("{}, {}", v.direction, t(state(s, c))))
            });
            Select::options("choose-version", options)
                .label(t("Direction"))
                .current(Some(&list[selected].0.id))
                .current_label(Some(&list[selected].1.direction))
                .menu_min_width(w.min(280.))
                .press_on_return(true)
                .open_state(&view.picker, |s: &mut Ink| {
                    &mut s.ext.requests.variations.review.as_mut().unwrap().picker
                })
                .on_choose(|s: &mut Ink, id, _| select(s, Some(id)))
                .build(k, popups)
        } else {
            text(title)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .min_w(0.)
                .shrink()
                .truncate()
                .help_when_truncated(title)
        };
        let caption = match target {
            Some((c, _)) => byline(s, c, false),
            None => text(node.map_or(t("Original missing"), |n| &n.name))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .min_w(0.)
                .shrink()
                .truncate(),
        };
        let mut frame = col().padding(4.).radius(k.radius.sm).child(preview);
        if active {
            frame = frame.border(2., ink().selection);
        }
        let choice = target.map(|(c, _)| c.id.clone());
        let button = col()
            .key(format!("variation/{index}"))
            .role("radio")
            .checked(active)
            .label(title)
            .w(w)
            .gap(4.)
            .pb(6.)
            .radius(k.radius.md)
            .child(row().w_full().h(h).center().child(frame))
            .child(row().w_full().h(20.).center().child(caption));
        strip = strip.child(
            col()
                .w(w)
                .gap(6.)
                .key(format!("column/{index}"))
                .child(row().w_full().h(26.).center().child(header))
                .child(
                    k.interactive(keyboard_control(button))
                        .keyboard_focus_only()
                        .on_press(move |s: &mut Ink| select(s, choice.as_deref())),
                ),
        );
    }
    let target = (!view.original).then_some(list[selected]);
    (strip, actions(s, target, view))
}

fn actions(s: &Ink, target: Option<(&Comment, &Variation)>, view: &Review) -> El {
    let k = &*kit();
    let root = target.map_or(s.ext.requests.variations.source.as_str(), |(c, _)| {
        c.node_id.as_deref().unwrap_or_default()
    });
    let node = s.full().nodes.get(root);
    let mut out = row()
        .key("actions")
        .w_full()
        .min_h(34.)
        .items_center()
        .gap(8.);
    if let Some((c, _)) = target
        && !c.resolved
        && holder(s, c).is_none()
        && let Some((id, rev)) = &view.discard
        && id == &c.id
        && let Some(node) = node
    {
        let id = id.clone();
        let rev = *rev;
        let warning = tf("Discard {0} and all edits to it?", &[&node.name]);
        return out
            .child(
                text(&warning)
                    .key("discard-warning")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .grow(1.)
                    .min_w(0.)
                    .truncate()
                    .help_when_truncated(&warning),
            )
            .child(
                Button::new(t("Cancel"))
                    .control_size(ControlSize::Large)
                    .on_press(|s: &mut Ink| {
                        if let Some(v) = &mut s.ext.requests.variations.review {
                            v.discard = None;
                        }
                    })
                    .build(k)
                    .key("cancel"),
            )
            .child(
                Button::new(t("Discard frame"))
                    .control_size(ControlSize::Large)
                    .variant(ButtonVariant::Danger)
                    .on_press(move |s: &mut Ink| {
                        discard(s, &id, rev);
                        advance(s, &id);
                    })
                    .build(k)
                    .key("confirm"),
            );
    }
    let name = target.map_or(t("Original"), |(_, v)| &v.direction);
    let mut info = col().key("selected").grow(1.).min_w(0.).gap(3.).child(
        text(name)
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .truncate()
            .help_when_truncated(name),
    );
    if let Some((c, _)) = target {
        let note = if let Some(reply) = c.replies.last() {
            reply.text.lines().next().unwrap_or_default().to_owned()
        } else if c.resolved || state(s, c) == "Deleted" {
            t(state(s, c)).to_owned()
        } else {
            status(s, c).1
        };
        info = info.child(
            text(&note)
                .key("note")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .help_when_truncated(&note),
        );
    }
    out = out.child(info);
    if let Some((c, _)) = target
        && !c.resolved
    {
        let id = c.id.clone();
        out = out.child(keyboard_control(mini(
            "thread".into(),
            &icons::MESSAGE,
            "View request",
            move |s, _| {
                settings::close(s);
                panel::open_pin(s, &id);
            },
        )));
    }
    let layer = root.to_owned();
    out = out.child(
        Button::new(t("Edit on canvas"))
            .control_size(ControlSize::Large)
            .disabled(node.is_none())
            .on_press(move |s: &mut Ink| {
                settings::close(s);
                s.reveal_layer(&layer);
            })
            .build(k)
            .key("edit"),
    );
    let Some((c, _)) = target.filter(|(c, _)| !c.resolved) else {
        return out;
    };
    let id = c.id.clone();
    if holder(s, c).is_some() {
        return out.child(
            Button::new(t("Stop request"))
                .control_size(ControlSize::Large)
                .on_press(move |s: &mut Ink| stop(s, &id))
                .build(k)
                .key("stop"),
        );
    }
    if node.is_none() {
        return out.child(
            Button::new(t("Resolve"))
                .control_size(ControlSize::Large)
                .on_press(move |s: &mut Ink| {
                    resolve(s, &id);
                    advance(s, &id);
                })
                .build(k)
                .key("resolve"),
        );
    }
    let rev = s.revision();
    let keep = id.clone();
    out.child(
        Button::new(t("Discard…"))
            .control_size(ControlSize::Large)
            .variant(ButtonVariant::Ghost)
            .disabled(!s.full().roots.iter().any(|id| id == root))
            .on_press(move |s: &mut Ink| {
                s.ext.requests.variations.error.clear();
                if let Some(v) = &mut s.ext.requests.variations.review {
                    v.discard = Some((id.clone(), rev));
                }
            })
            .build(k)
            .key("discard"),
    )
    .child(
        Button::new(t("Keep"))
            .control_size(ControlSize::Large)
            .variant(ButtonVariant::Contrast)
            .on_press(move |s: &mut Ink| {
                resolve(s, &keep);
                advance(s, &keep);
            })
            .build(k)
            .key("keep"),
    )
}

fn advance(s: &mut Ink, id: &str) {
    let Some(view) = &s.ext.requests.variations.review else {
        return;
    };
    let list = members(s, &view.set);
    if list.iter().any(|(c, _)| c.id == id && !c.resolved) {
        return;
    }
    if let Some((c, _)) = list.into_iter().find(|(c, _)| !c.resolved) {
        let next = c.id.clone();
        select(s, Some(&next));
    } else {
        settings::close(s);
    }
}
