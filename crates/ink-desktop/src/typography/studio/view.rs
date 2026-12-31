use std::{borrow::Cow, time::Duration};

use crate::widgets::Button;
use rune::{El, GrowthSpec, Key, Pixels, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize, TextInput};

use super::{Role, Session, apply, close, draw, rerank, session, state};
use crate::{
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit, space},
    typography::section::note,
};

pub(in crate::typography) fn panel(s: &Ink) -> Option<El> {
    let active = session(s)?;
    let k = &*kit();
    let mut body = col()
        .key("studio")
        .w_full()
        .max_w(320.)
        .gap(space::ROW)
        .child(
            row().h(24.).items_center().child(
                text(t("Font Studio"))
                    .font(ink().title)
                    .color(k.c.text_base),
            ),
        )
        .child(roles(active))
        .child(note(&scope(active)).min_h(16.))
        .child(search(s, active));
    let label = match active.role {
        None => "Apply pair",
        Some(Role::Heading) => "Apply heading",
        Some(Role::Body) => "Apply body",
    };
    if active.profiles.is_none() {
        body = body.child(note(t("Reading local fonts…")).key("studio/status"));
    } else if active.rows.is_empty() {
        body = body.child(
            note(t(
                "No matches. Try another family or mood, or turn off Similar.",
            ))
            .key("studio/status"),
        );
    } else {
        body = body.child(list(active)).child(picture(active));
        if let Some(proof) = active.proof() {
            match &proof.preview {
                Ok(result) => {
                    body = body.child(
                        note(&tf(
                            "Missing glyphs {0}    Wrap changes {1}    Overflow {2}",
                            &[
                                &result.missing.to_string(),
                                &result.rewrapped.to_string(),
                                &result.overflow.to_string(),
                            ],
                        ))
                        .key("studio/diagnostics")
                        .min_h(16.),
                    );
                }
                Err(message) => {
                    body = body.child(
                        note(&tf("Preview unavailable. {0}", &[message])).key("studio/error"),
                    );
                }
            }
            if proof.shared > 0 {
                body = body.child(note(&tn(
                    proof.shared,
                    "{0} layer will keep its shared font. Edit the text style to change it.",
                    "{0} layers will keep their shared fonts. Edit the text styles to change them.",
                )).key("studio/shared"));
            }
            if proof.bound > 0 {
                body = body.child(
                    note(&tn(
                        proof.bound,
                        "{0} layer will keep its font variable.",
                        "{0} layers will keep their font variables.",
                    ))
                    .key("studio/bound"),
                );
            }
            if proof.batch.commands.is_empty() && proof.shared + proof.bound == 0 {
                body = body.child(
                    note(t("The selection already uses these fonts.")).key("studio/unchanged"),
                );
            }
        }
    }
    let request = active
        .proof()
        .map(|p| p.batch.request_id.clone())
        .unwrap_or_default();
    let cancel = Button::new(t("Cancel"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .on_press(close)
        .build(k)
        .key("studio/cancel")
        .grow(1.);
    let commit = Button::new(t(label))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .disabled(!active.ready())
        .on_press(move |s: &mut Ink, tx: &mut Tx| apply(s, tx, &request))
        .build(k)
        .key("studio/apply")
        .w(174.);
    Some(
        col().w_full().padding(space::EDGE).child(
            body.child(
                row()
                    .key("studio/actions")
                    .gap(space::ROW)
                    .child(cancel)
                    .child(commit),
            ),
        ),
    )
}

fn roles(active: &Session) -> El {
    let k = &*kit();
    let mut bar = row()
        .h(space::LARGE)
        .w_full()
        .padding(2.)
        .gap(2.)
        .radius(k.radius.sm)
        .fill(ink().field);
    for (role, label) in [
        (None, "Pair"),
        (Some(Role::Heading), "Heading"),
        (Some(Role::Body), "Body"),
    ] {
        let on = role == active.role;
        let both = active.both_roles();
        let enabled = role.is_some() || both;
        let color = if !enabled {
            k.c.text_muted
        } else if on {
            ink().on_row
        } else {
            k.c.text_base
        };
        let mut button = row()
            .key(format!("studio/{label}"))
            .grow(1.)
            .center()
            .radius(k.radius.xs)
            .role("button")
            .checked(on)
            .disabled(!enabled)
            .label(t(label))
            .child(text(t(label)).font(k.ty.ui_medium).color(color));
        if enabled {
            button = button
                .keyboard_focus_only()
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    if let Some(active) = state(s).session.as_mut() {
                        if !both && let Some(role) = role {
                            for target in std::sync::Arc::make_mut(&mut active.targets) {
                                target.role = role;
                            }
                        }
                        active.role = role;
                        rerank(s, tx);
                    }
                });
            button = if on {
                button.fill(ink().row)
            } else {
                k.interactive(button)
            };
        }
        bar = bar.child(button);
    }
    bar
}

fn scope(active: &Session) -> String {
    if let Some(words) = &active.words {
        return tf(
            "Selected words, {0}",
            &[&words.text[words.range.clone()]
                .chars()
                .take(32)
                .collect::<String>()],
        );
    }
    let count = |role| {
        active
            .targets
            .iter()
            .filter(|target| target.role == role)
            .count()
    };
    let keep = |role| {
        let family = active.family(role);
        if active
            .targets
            .iter()
            .any(|target| target.role == role && target.family != family)
        {
            t("Mixed")
        } else {
            family
        }
    };
    match active.role {
        Some(Role::Body) if count(Role::Heading) > 0 => tf(
            "Keep heading, {0}     Change body, {1}",
            &[
                keep(Role::Heading),
                &tn(count(Role::Body), "{0} layer", "{0} layers"),
            ],
        ),
        Some(Role::Heading) if count(Role::Body) > 0 => tf(
            "Keep body, {0}     Change heading, {1}",
            &[
                keep(Role::Body),
                &tn(count(Role::Heading), "{0} layer", "{0} layers"),
            ],
        ),
        Some(role) => tf(
            "{0}, {1}",
            &[keep(role), &tn(count(role), "{0} layer", "{0} layers")],
        ),
        None => tf(
            "{0}, {1}",
            &[
                &tn(count(Role::Heading), "{0} heading", "{0} headings"),
                &tn(count(Role::Body), "{0} body layer", "{0} body layers"),
            ],
        ),
    }
}

fn search(s: &Ink, active: &Session) -> El {
    let k = &*kit();
    let input = TextInput::new(&s.ext.typography.studio.search)
        .width(None)
        .height(space::LARGE)
        .text_style(k.ty.ui)
        .placeholder(t("Family or mood, e.g. classic"))
        .label(t("Search by font family or mood"))
        .on_edit(|s: &mut Ink| &mut state(s).search)
        .on_change(rerank)
        .on_key(|s: &mut Ink, e, tx| {
            if e.key == Key::Escape {
                close(s, tx);
                return true;
            }
            let Some(active) = state(s).session.as_mut() else {
                return false;
            };
            match e.key {
                Key::Down => {
                    active.cursor = (active.cursor + 1).min(active.rows.len().saturating_sub(1))
                }
                Key::Up => active.cursor = active.cursor.saturating_sub(1),
                _ => return false,
            }
            active.hover = None;
            tx.scroll_into_view_in("studio/list", format!("studio/result/{}", active.cursor));
            draw(s);
            true
        })
        .build(k)
        .key("studio/search")
        .grow(1.)
        .min_w(0.);
    let similar = Button::new(t(if active.similar {
        "Show all"
    } else {
        "Similar"
    }))
    .variant(ButtonVariant::Neutral)
    .control_size(ControlSize::Large)
    .on_press(|s: &mut Ink, tx: &mut Tx| {
        if let Some(active) = state(s).session.as_mut() {
            active.similar = !active.similar;
            rerank(s, tx);
        }
    })
    .build(k)
    .key("studio/similar")
    .w(92.)
    .help(t("Rank by similarity to the selection"));
    row()
        .w_full()
        .h(space::LARGE)
        .gap(space::ROW)
        .child(input)
        .child(similar)
}

fn list(active: &Session) -> El {
    let list = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        active.rows.len(),
        44.,
        |_: &Ink, i| Cow::Owned(format!("studio/result/{i}")),
        |s: &Ink, i| result(s, i).unwrap_or_else(el),
    );
    kit().scroll_bar(
        col()
            .key("studio/list")
            .h(44. * active.rows.len().min(3) as f32)
            .scroll(ScrollSpec::default())
            .role("listbox")
            .child(list),
    )
}

fn result(s: &Ink, i: usize) -> Option<El> {
    let active = session(s)?;
    let faces = active.profiles.as_ref()?;
    let choice = active.rows.get(i)?;
    let face = &faces[choice.heading.or(choice.body)?];
    let (label, mut reason) =
        if let Some(partner) = choice.body.filter(|_| choice.heading.is_some()) {
            let body = &faces[partner];
            let why = if face.contrasts(body) {
                t("contrasting shapes")
            } else if face.close_proportions(body) {
                t("similar proportions")
            } else {
                t(body.mood)
            };
            (
                format!("{} + {}", face.name, body.name),
                tf(
                    "{0} + {1}, {2}",
                    &[t(face.class), &body.class.to_lowercase(), why],
                ),
            )
        } else {
            let role = active.role?;
            let source = active.family(role);
            let other = active.family(if role == Role::Body {
                Role::Heading
            } else {
                Role::Body
            });
            let mut reason = tf("{0}, {1}", &[t(face.class), t(face.mood)]);
            let original = faces.iter().find(|f| f.name.eq_ignore_ascii_case(source));
            if !source.is_empty()
                && original.is_none()
                && !ink_scene::text::Fonts::of(s.full()).has(source)
            {
                reason = tf("{0}, substitute for {1}", &[&reason, source]);
            } else if active.similar && original.is_some_and(|base| face.close_proportions(base)) {
                reason = tf("{0}, proportions near {1}", &[&reason, source]);
            } else if faces.iter().any(|f| f.name == other && face.contrasts(f)) {
                reason = tf("{0}, contrasts with {1}", &[&reason, other]);
            }
            (face.name.clone(), reason)
        };
    if face.attached || choice.body.is_some_and(|b| faces[b].attached) {
        reason = tf("In this document, {0}", &[&reason]);
    }
    let k = &*kit();
    let item = col()
        .w_full()
        .h(44.)
        .px(8.)
        .py(4.)
        .radius(k.radius.sm)
        .role("option")
        .checked(active.cursor == i)
        .label(label.clone())
        .key(format!("studio/result/{i}"))
        .help(format!("{label}, {reason}"))
        .keyboard_focus_only()
        .hover_delays(Duration::from_millis(120), Duration::ZERO)
        .on_hover_change(move |s: &mut Ink, over, _| {
            let Some(active) = state(s).session.as_mut() else {
                return;
            };
            if over && i < active.rows.len() {
                active.hover = Some(i);
            } else if active.hover == Some(i) {
                active.hover = None;
            }
            draw(s);
        })
        .on_press(move |s: &mut Ink| {
            if let Some(active) = state(s).session.as_mut()
                && i < active.rows.len()
            {
                active.cursor = i;
                active.hover = None;
                draw(s);
            }
        })
        .child(
            text(label)
                .font(k.ty.ui_medium)
                .h(18.)
                .color(k.c.text_base)
                .truncate(),
        )
        .child(
            text(reason)
                .font(k.ty.small)
                .h(18.)
                .color(k.c.text_muted)
                .truncate(),
        );
    Some(if active.cursor == i {
        item.fill(k.c.hover)
    } else {
        k.interactive(item)
    })
}

fn picture(active: &Session) -> El {
    let k = &*kit();
    let mut surface = row()
        .key("studio/preview")
        .h(148.)
        .w_full()
        .radius(k.radius.sm)
        .center()
        .fill(k.c.bg_deep);
    let Some(proof) = active.proof() else {
        return surface.child(note(t("Rendering preview…")));
    };
    let Ok(result) = &proof.preview else {
        return surface;
    };
    let p = &result.picture;
    if result.light_backdrop == Some(k.dark) {
        surface = surface.fill(k.c.text_base);
    }
    let pixels = Pixels::from_shared(p.width, p.height, p.rgba.clone());
    surface.child(
        el().size(p.width as f32 / 2., p.height as f32 / 2.)
            .pixels(&pixels),
    )
}
